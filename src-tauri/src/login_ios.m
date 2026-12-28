// The login on iOS (ios_login.rs): the service's web login in a web view of
// its own, which remembers Telefónica's sign-in between logins as a browser
// does. It starts hidden: while that sign-in lasts, the service gives a new
// session with nothing to type; otherwise it is shown for the phone number
// and the SMS.
//
// Everything here runs on the main thread, but `cumulo_login_poll`, which
// any thread may call.

#import <UIKit/UIKit.h>
#import <WebKit/WebKit.h>

@interface CumuloLogin : UIViewController <WKNavigationDelegate, UIAdaptivePresentationControllerDelegate>
@property(nonatomic, strong) WKWebView *web;
@property(nonatomic, copy) NSString *host;
@property(nonatomic, strong) NSURL *start;
@property(nonatomic, copy) NSString *failure;
@property(nonatomic) BOOL shown;
@property(nonatomic) BOOL closed;
@end

static CumuloLogin *current;
static NSObject *lock;
static NSString *snapshot;

__attribute__((constructor)) static void prepare(void) {
  lock = [NSObject new];
}

static void on_main(dispatch_block_t work) {
  if (NSThread.isMainThread) {
    work();
  } else {
    dispatch_async(dispatch_get_main_queue(), work);
  }
}

/// The login's own store: apart from the app's page, and kept on disk.
static WKWebsiteDataStore *store(void) {
  NSUUID *identifier = [[NSUUID alloc] initWithUUIDString:@"6E0C0B5D-7D0B-4B7E-9C1B-2F5D3A6C81E4"];
  return [WKWebsiteDataStore dataStoreForIdentifier:identifier];
}

/// Where the sign-in's session-only cookies are kept. WebKit drops them when
/// the app ends, which on iOS is as soon as the system wants the memory: as
/// if a browser closed each time the user looked away. A file and not the
/// keychain, whose entries outlive the app.
static NSURL *kept_file(void) {
  NSURL *support = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
                                                       inDomains:NSUserDomainMask]
                       .firstObject;
  return [[support URLByAppendingPathComponent:NSBundle.mainBundle.bundleIdentifier ?: @"cumulo"]
      URLByAppendingPathComponent:@"ios-sign-in.plist"];
}

static NSArray<NSHTTPCookie *> *kept_cookies(void) {
  NSData *data = [NSData dataWithContentsOfURL:kept_file()];
  if (!data) return @[];
  NSSet *classes = [NSSet setWithObjects:NSArray.class, NSDictionary.class, NSString.class, NSNumber.class,
                                         NSDate.class, NSURL.class, nil];
  NSArray *all = [NSKeyedUnarchiver unarchivedObjectOfClasses:classes fromData:data error:nil];
  NSMutableArray *cookies = [NSMutableArray array];
  if (![all isKindOfClass:NSArray.class]) return cookies;
  for (NSDictionary *properties in all) {
    if (![properties isKindOfClass:NSDictionary.class]) continue;
    NSHTTPCookie *cookie = [NSHTTPCookie cookieWithProperties:properties];
    if (cookie) [cookies addObject:cookie];
  }
  return cookies;
}

static BOOL same_cookie(NSHTTPCookie *one, NSHTTPCookie *other) {
  return [one.name isEqualToString:other.name] && [one.domain isEqualToString:other.domain] &&
         [one.path isEqualToString:other.path];
}

static UIWindow *window(void) {
  for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
    if (![scene isKindOfClass:UIWindowScene.class]) continue;
    UIWindowScene *windows = (UIWindowScene *)scene;
    if (windows.keyWindow) return windows.keyWindow;
    if (windows.windows.firstObject) return windows.windows.firstObject;
  }
  return nil;
}

static BOOL is_session_cookie(NSHTTPCookie *cookie) {
  return [cookie.name isEqualToString:@"JSESSIONID"] || [cookie.name isEqualToString:@"validationKey"];
}

static void set_snapshot(NSDictionary *state) {
  NSData *json = [NSJSONSerialization dataWithJSONObject:state options:0 error:nil];
  @synchronized(lock) {
    snapshot = json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : nil;
  }
}

@implementation CumuloLogin

- (void)viewDidLoad {
  [super viewDidLoad];
  self.view.backgroundColor = UIColor.systemBackgroundColor;
  self.navigationItem.leftBarButtonItem =
      [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
                                                    target:self
                                                    action:@selector(cancel)];
  // A page that didn't load (no network for a moment) is loaded again.
  self.navigationItem.rightBarButtonItem =
      [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemRefresh
                                                    target:self
                                                    action:@selector(reload)];
}

- (void)reload {
  if (self.web.URL) {
    [self.web reload];
  } else {
    [self.web loadRequest:[NSURLRequest requestWithURL:self.start]];
  }
}

- (void)cancel {
  self.closed = YES;
  [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

// Dragged down.
- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
  self.closed = YES;
}

- (void)failed:(NSError *)error {
  // A page left for another one (the login's redirects) isn't a failure.
  if ([error.domain isEqualToString:NSURLErrorDomain] && error.code == NSURLErrorCancelled) return;
  if ([error.domain isEqualToString:@"WebKitErrorDomain"]) return;
  self.failure = error.localizedDescription;
}

- (void)webView:(WKWebView *)web didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
  [self failed:error];
}

- (void)webView:(WKWebView *)web didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
  [self failed:error];
}

- (void)webView:(WKWebView *)web didStartProvisionalNavigation:(WKNavigation *)navigation {
  self.failure = nil;
}

@end

static void end_current(void) {
  CumuloLogin *login = current;
  current = nil;
  if (!login) return;
  login.web.navigationDelegate = nil;
  [login.web stopLoading];
  [login.web removeFromSuperview];
  [login.navigationController dismissViewControllerAnimated:YES completion:nil];
}

/// Start a login at `url`, hidden. The session cookies `host` left from the
/// last one go first, so that the ones seen are this login's; and the
/// sign-in's that went with the app come back.
void cumulo_login_start(const char *url, const char *host) {
  NSURL *address = [NSURL URLWithString:@(url)];
  NSString *service = @(host);
  set_snapshot(@{});
  on_main(^{
    end_current();
    CumuloLogin *login = [CumuloLogin new];
    login.host = service;
    login.start = address;
    current = login;
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = store();
    UIWindow *behind = window();
    WKWebView *web = [[WKWebView alloc] initWithFrame:behind ? behind.bounds : CGRectMake(0, 0, 390, 700)
                                        configuration:configuration];
    web.navigationDelegate = login;
    login.web = web;
    // Under the app's page: a web view outside any window doesn't run as
    // it should.
    [behind insertSubview:web atIndex:0];
    WKHTTPCookieStore *cookies = configuration.websiteDataStore.httpCookieStore;
    [cookies getAllCookies:^(NSArray<NSHTTPCookie *> *all) {
      dispatch_group_t group = dispatch_group_create();
      for (NSHTTPCookie *cookie in all) {
        if (!is_session_cookie(cookie) || ![cookie.domain hasSuffix:service]) continue;
        dispatch_group_enter(group);
        [cookies deleteCookie:cookie
            completionHandler:^{
              dispatch_group_leave(group);
            }];
      }
      for (NSHTTPCookie *cookie in kept_cookies()) {
        BOOL there = NO;
        for (NSHTTPCookie *other in all) there = there || same_cookie(cookie, other);
        if (there) continue;
        dispatch_group_enter(group);
        [cookies setCookie:cookie
            completionHandler:^{
              dispatch_group_leave(group);
            }];
      }
      dispatch_group_notify(group, dispatch_get_main_queue(), ^{
        if (current == login) [web loadRequest:[NSURLRequest requestWithURL:address]];
      });
    }];
  });
}

/// Show the login over the app, for the user to go on with it.
void cumulo_login_show(const char *title) {
  NSString *name = @(title);
  on_main(^{
    CumuloLogin *login = current;
    if (!login || login.shown) return;
    UIViewController *top = window().rootViewController;
    while (top.presentedViewController) top = top.presentedViewController;
    if (!top) return;
    login.shown = YES;
    login.title = name;
    UIView *view = login.view;
    [login.web removeFromSuperview];
    login.web.translatesAutoresizingMaskIntoConstraints = NO;
    [view addSubview:login.web];
    UILayoutGuide *safe = view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
      [login.web.topAnchor constraintEqualToAnchor:safe.topAnchor],
      [login.web.bottomAnchor constraintEqualToAnchor:view.bottomAnchor],
      [login.web.leadingAnchor constraintEqualToAnchor:view.leadingAnchor],
      [login.web.trailingAnchor constraintEqualToAnchor:view.trailingAnchor],
    ]];
    UINavigationController *sheet = [[UINavigationController alloc] initWithRootViewController:login];
    sheet.modalPresentationStyle = UIModalPresentationPageSheet;
    sheet.presentationController.delegate = login;
    [top presentViewController:sheet animated:YES completion:nil];
  });
}

/// How the login is, as JSON (`ios_login::Snapshot`): as of the last call,
/// since the cookies are read on the main thread meanwhile. To be freed with
/// `cumulo_login_free`.
char *cumulo_login_poll(void) {
  dispatch_async(dispatch_get_main_queue(), ^{
    CumuloLogin *login = current;
    if (!login) return;
    [login.web.configuration.websiteDataStore.httpCookieStore getAllCookies:^(NSArray<NSHTTPCookie *> *all) {
      if (current != login) return;
      NSMutableArray *cookies = [NSMutableArray array];
      for (NSHTTPCookie *cookie in all) {
        if (!is_session_cookie(cookie)) continue;
        [cookies addObject:@{@"name" : cookie.name, @"domain" : cookie.domain, @"value" : cookie.value}];
      }
      set_snapshot(@{
        @"closed" : @(login.closed),
        @"loading" : @(login.web.loading),
        @"url" : login.web.URL.absoluteString ?: @"",
        @"failure" : login.failure ?: NSNull.null,
        @"cookies" : cookies,
      });
    }];
  });
  @synchronized(lock) {
    return strdup(snapshot ? snapshot.UTF8String : "{}");
  }
}

void cumulo_login_free(char *text) {
  free(text);
}

/// The login worked: keep the sign-in's session-only cookies for the next
/// one (`kept_file`). Not the service's session: the CLI has it.
void cumulo_login_keep(void) {
  on_main(^{
    [store().httpCookieStore getAllCookies:^(NSArray<NSHTTPCookie *> *all) {
      NSMutableArray *kept = [NSMutableArray array];
      for (NSHTTPCookie *cookie in all) {
        if (cookie.sessionOnly && !is_session_cookie(cookie) && cookie.properties) [kept addObject:cookie.properties];
      }
      NSURL *file = kept_file();
      NSData *data = [NSKeyedArchiver archivedDataWithRootObject:kept requiringSecureCoding:YES error:nil];
      [NSFileManager.defaultManager createDirectoryAtURL:file.URLByDeletingLastPathComponent
                             withIntermediateDirectories:YES
                                              attributes:nil
                                                   error:nil];
      // Readable with the iPhone locked (music may need to sign in again),
      // but not before it is first unlocked, nor in its backups.
      [data writeToURL:file
               options:NSDataWritingAtomic | NSDataWritingFileProtectionCompleteUntilFirstUserAuthentication
                 error:nil];
      [file setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
    }];
  });
}

/// The login is over: its web view goes.
void cumulo_login_end(void) {
  on_main(^{
    end_current();
  });
  set_snapshot(@{});
}

/// Forget Telefónica's sign-in too (the user logged out).
void cumulo_login_forget(void) {
  on_main(^{
    [NSFileManager.defaultManager removeItemAtURL:kept_file() error:nil];
    [store() removeDataOfTypes:WKWebsiteDataStore.allWebsiteDataTypes
                 modifiedSince:NSDate.distantPast
             completionHandler:^{
             }];
  });
}
