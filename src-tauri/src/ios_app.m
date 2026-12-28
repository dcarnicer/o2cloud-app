// What the iPhone app asks of iOS beyond its page (ios_app.rs): showing a
// file (Quick Look), handing it to another app (the share sheet), playing
// music with the screen locked, and a few facts of the device.
//
// Compiled with modules, so that each framework is linked by itself: the
// Xcode project doesn't list them.

@import AVFAudio;
@import Foundation;
@import QuickLook;
@import UIKit;
@import WebKit;
#include <sys/utsname.h>

static void in_main(dispatch_block_t work) {
  if (NSThread.isMainThread) {
    work();
  } else {
    dispatch_sync(dispatch_get_main_queue(), work);
  }
}

/// The view controller on top: a sheet goes over whatever there is.
static UIViewController *top_controller(void) {
  UIWindow *window = nil;
  for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
    if (![scene isKindOfClass:UIWindowScene.class]) continue;
    UIWindowScene *windows = (UIWindowScene *)scene;
    window = windows.keyWindow ?: windows.windows.firstObject;
    if (window) break;
  }
  UIViewController *top = window.rootViewController;
  while (top.presentedViewController && !top.presentedViewController.isBeingDismissed) {
    top = top.presentedViewController;
  }
  return top;
}

/// Until the page paints itself, the web view is as the launch screen: not
/// a white flash in the dark.
void cumulo_dress(void *view) {
  WKWebView *web = (__bridge WKWebView *)view;
  UIColor *color = [UIColor colorNamed:@"LaunchBackground"];
  if (!color) return;
  web.opaque = NO;
  web.backgroundColor = color;
  web.scrollView.backgroundColor = color;
  web.underPageBackgroundColor = color;
}

/// The one file Quick Look shows.
@interface CumuloPreview : NSObject <QLPreviewControllerDataSource, QLPreviewControllerDelegate>
@property(nonatomic, strong) NSURL *file;
@end

@implementation CumuloPreview
- (NSInteger)numberOfPreviewItemsInPreviewController:(QLPreviewController *)controller {
  return 1;
}
- (id<QLPreviewItem>)previewController:(QLPreviewController *)controller previewItemAtIndex:(NSInteger)index {
  return self.file;
}
// Only to look at: nothing is drawn on a copy that goes away.
- (QLPreviewItemEditingMode)previewController:(QLPreviewController *)controller
                    editingModeForPreviewItem:(id<QLPreviewItem>)item {
  return QLPreviewItemEditingModeDisabled;
}
@end

// Quick Look doesn't keep its data source.
static CumuloPreview *preview;

/// Whether Quick Look can show the file at `path`.
bool cumulo_can_preview(const char *path) {
  __block BOOL can = NO;
  NSURL *file = [NSURL fileURLWithPath:@(path)];
  in_main(^{
    can = [QLPreviewController canPreviewItem:file];
  });
  return can;
}

/// Show the file at `path`, or (`share`) offer it to other apps, «Guardar en
/// Archivos» among them. False with no window to do it over.
bool cumulo_present_file(const char *path, bool share) {
  __block BOOL shown = NO;
  NSURL *file = [NSURL fileURLWithPath:@(path)];
  in_main(^{
    UIViewController *top = top_controller();
    if (!top) return;
    UIViewController *sheet;
    if (share) {
      UIActivityViewController *activities = [[UIActivityViewController alloc] initWithActivityItems:@[ file ]
                                                                               applicationActivities:nil];
      // An iPad asks where it comes from, and crashes without it.
      activities.popoverPresentationController.sourceView = top.view;
      activities.popoverPresentationController.sourceRect =
          CGRectMake(CGRectGetMidX(top.view.bounds), CGRectGetMaxY(top.view.bounds) - 1, 1, 1);
      sheet = activities;
    } else {
      preview = [CumuloPreview new];
      preview.file = file;
      QLPreviewController *look = [QLPreviewController new];
      look.dataSource = preview;
      look.delegate = preview;
      sheet = look;
    }
    [top presentViewController:sheet animated:YES completion:nil];
    shown = YES;
  });
  return shown;
}

/// Music goes on with the iPhone locked or silenced, as in any player. Only
/// says what kind of sound this is: what other apps play stops when a song
/// starts, not before.
void cumulo_audio_session(void) {
  [AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryPlayback error:nil];
}

static UIBackgroundTaskIdentifier background;
static int working;

/// A download begins: the screen doesn't lock by itself, and if the user
/// leaves the app, iOS gives it a while to go on.
void cumulo_work_begin(void) {
  in_main(^{
    if (working++) return;
    UIApplication *app = UIApplication.sharedApplication;
    app.idleTimerDisabled = YES;
    background = [app beginBackgroundTaskWithExpirationHandler:^{
      [app endBackgroundTask:background];
      background = UIBackgroundTaskInvalid;
    }];
  });
}

void cumulo_work_end(void) {
  in_main(^{
    if (working == 0 || --working) return;
    UIApplication *app = UIApplication.sharedApplication;
    app.idleTimerDisabled = NO;
    if (background != UIBackgroundTaskInvalid) [app endBackgroundTask:background];
    background = UIBackgroundTaskInvalid;
  });
}

/// What is free for something the user asked for (iOS makes room for it);
/// -1 if it isn't known.
int64_t cumulo_free_space(void) {
  NSURL *home = [NSURL fileURLWithPath:NSHomeDirectory()];
  NSNumber *free = nil;
  [home getResourceValue:&free forKey:NSURLVolumeAvailableCapacityForImportantUsageKey error:nil];
  return free ? free.longLongValue : -1;
}

/// Leave a file out of the iPhone's backups.
void cumulo_no_backup(const char *path) {
  [[NSURL fileURLWithPath:@(path)] setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
}

/// Open an address outside the app.
void cumulo_open_url(const char *url) {
  NSURL *address = [NSURL URLWithString:@(url)];
  if (!address) return;
  in_main(^{
    [UIApplication.sharedApplication openURL:address options:@{} completionHandler:nil];
  });
}

/// «iPhone19,7 · iOS 27.3». To be freed with `free`.
char *cumulo_device(void) {
  struct utsname name;
  uname(&name);
  NSString *model = NSProcessInfo.processInfo.environment[@"SIMULATOR_MODEL_IDENTIFIER"] ?: @(name.machine);
  __block NSString *version = nil;
  in_main(^{
    version = UIDevice.currentDevice.systemVersion;
  });
  return strdup([NSString stringWithFormat:@"%@ · iOS %@", model, version].UTF8String);
}
