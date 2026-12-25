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
/// last one go first, so that the ones seen are this login's.
void cumulo_login_start(const char *url, const char *host) {
  NSURL *address = [NSURL URLWithString:@(url)];
  NSString *service = @(host);
  set_snapshot(@{});
  on_main(^{
    end_current();
    CumuloLogin *login = [CumuloLogin new];
    login.host = service;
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
    [store() removeDataOfTypes:WKWebsiteDataStore.allWebsiteDataTypes
                 modifiedSince:NSDate.distantPast
             completionHandler:^{
             }];
  });
}
