// What uploading asks of iOS (ios_uploads.rs): the system's pickers of
// photos and files, what network there is, and going on for a while once the
// app isn't in sight.
//
// The pickers and the time behind are the main thread's: any thread may call
// what is declared here, which goes there by itself.

@import BackgroundTasks;
@import Foundation;
@import Network;
@import Photos;
@import PhotosUI;
@import UIKit;
@import UniformTypeIdentifiers;

// ios_app.m
UIViewController *cumulo_top_controller(void);
void cumulo_keep_awake(bool awake);

static void on_main(dispatch_block_t work) {
  if (NSThread.isMainThread) {
    work();
  } else {
    dispatch_async(dispatch_get_main_queue(), work);
  }
}

// ---------- The pickers ----------

/// Told once of what was chosen, as a JSON array of texts: empty if nothing
/// was, NULL if the picker couldn't be shown.
typedef void (*CumuloPicked)(void *context, const char *json);

/// The picker on screen, and who waits for it.
@interface CumuloPicker
    : NSObject <PHPickerViewControllerDelegate, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate>
@property(nonatomic) void *context;
@property(nonatomic) CumuloPicked picked;
@end

// A picker doesn't keep its delegate.
static CumuloPicker *picker;

@implementation CumuloPicker

- (void)finish:(NSArray<NSString *> *)chosen {
  if (picker != self) return;
  picker = nil;
  NSData *json = [NSJSONSerialization dataWithJSONObject:chosen options:0 error:nil];
  NSString *text = json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : @"[]";
  self.picked(self.context, text.UTF8String);
}

- (void)picker:(PHPickerViewController *)view didFinishPicking:(NSArray<PHPickerResult *> *)results {
  [view dismissViewControllerAnimated:YES completion:nil];
  NSMutableArray<NSString *> *chosen = [NSMutableArray arrayWithCapacity:results.count];
  // One with no identifier can't be read: it is told as the empty text.
  for (PHPickerResult *result in results) [chosen addObject:result.assetIdentifier ?: @""];
  [self finish:chosen];
}

- (void)documentPicker:(UIDocumentPickerViewController *)view didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
  NSMutableArray<NSString *> *chosen = [NSMutableArray arrayWithCapacity:urls.count];
  for (NSURL *url in urls) {
    if (url.path) [chosen addObject:url.path];
  }
  [self finish:chosen];
}

- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)view {
  [self finish:@[]];
}

// Swiped away.
- (void)presentationControllerDidDismiss:(UIPresentationController *)presentation {
  [self finish:@[]];
}

@end

static void pick(UIViewController *(^make)(CumuloPicker *), void *context, CumuloPicked picked) {
  on_main(^{
    UIViewController *top = cumulo_top_controller();
    if (!top || picker) {
      picked(context, NULL);
      return;
    }
    picker = [CumuloPicker new];
    picker.context = context;
    picker.picked = picked;
    UIViewController *view = make(picker);
    view.presentationController.delegate = picker;
    [top presentViewController:view animated:YES completion:nil];
  });
}

/// The photos and videos of the library, as many as wanted: their PhotoKit
/// identifiers, in the order iOS gives them.
void cumulo_pick_photos(void *context, CumuloPicked picked) {
  pick(
      ^UIViewController *(CumuloPicker *delegate) {
        // Without the library, a result has no identifier.
        PHPickerConfiguration *asks =
            [[PHPickerConfiguration alloc] initWithPhotoLibrary:PHPhotoLibrary.sharedPhotoLibrary];
        asks.selectionLimit = 0;
        PHPickerViewController *view = [[PHPickerViewController alloc] initWithConfiguration:asks];
        view.delegate = delegate;
        return view;
      },
      context, picked);
}

/// Files of the iPhone, of iCloud or of any app that offers its own: the
/// paths of the copies iOS makes of them for this one.
void cumulo_pick_files(void *context, CumuloPicked picked) {
  pick(
      ^UIViewController *(CumuloPicker *delegate) {
        // `data` and not `item`: that one also takes the documents that are
        // a folder inside.
        UIDocumentPickerViewController *view =
            [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:@[ UTTypeData ] asCopy:YES];
        view.allowsMultipleSelection = YES;
        view.shouldShowFileExtensions = YES;
        view.delegate = delegate;
        return view;
      },
      context, picked);
}

/// Let what is at `path` be read with the iPhone locked, once unlocked since
/// it started: an upload goes on then. A file keeps what it had elsewhere.
void cumulo_readable_behind(const char *path) {
  [NSFileManager.defaultManager
      setAttributes:@{NSFileProtectionKey : NSFileProtectionCompleteUntilFirstUserAuthentication}
       ofItemAtPath:@(path)
              error:nil];
}

/// The app's own page in iOS's Settings.
void cumulo_open_settings(void) {
  on_main(^{
    NSURL *settings = [NSURL URLWithString:UIApplicationOpenSettingsURLString];
    [UIApplication.sharedApplication openURL:settings options:@{} completionHandler:nil];
  });
}

// ---------- The network ----------

/// 0, none; 1, one that costs nothing; 2, mobile data, or another that iOS
/// calls expensive (the Wi‑Fi another phone shares).
static int kind_of(nw_path_t path) {
  if (nw_path_get_status(path) != nw_path_status_satisfied) return 0;
  return nw_path_is_expensive(path) || nw_path_uses_interface_type(path, nw_interface_type_cellular) ? 2 : 1;
}

/// Tell `changed` of the network there is, and of each change of it, on a
/// thread of its own. The first is told before this returns: iOS knows it at
/// once, and it isn't waited for any longer than that.
void cumulo_network_watch(void (*changed)(int kind)) {
  static nw_path_monitor_t monitor;
  dispatch_semaphore_t said = dispatch_semaphore_create(0);
  __block BOOL waiting = YES;
  monitor = nw_path_monitor_create();
  nw_path_monitor_set_queue(monitor, dispatch_queue_create("cumulo.network", DISPATCH_QUEUE_SERIAL));
  nw_path_monitor_set_update_handler(monitor, ^(nw_path_t path) {
    changed(kind_of(path));
    if (waiting) dispatch_semaphore_signal(said);
    waiting = NO;
  });
  nw_path_monitor_start(monitor);
  dispatch_semaphore_wait(said, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 2));
}

// ---------- Going on behind ----------
//
// While there are uploads, iOS is asked to let them go on when the app isn't
// in sight. From iOS 26, with a continued processing task: as long as they
// take, with their progress on the lock screen, where the user can stop them.
// It is asked for with the app in sight, as iOS wants. Before that, or if iOS
// doesn't grant it, with the seconds any app gets (`spare`).

/// What is told to the app (ios_uploads.rs): it is in sight; iOS cuts the
/// uploads now (it must be done with them when it returns); they may go on,
/// still behind; iOS woke it for the automatic copy; and wants no more of it
/// (saved when it returns).
enum { CumuloInSight = 0, CumuloCut = 1, CumuloGoOn = 2, CumuloWoken = 3, CumuloAsleep = 4 };
static void (*tell)(int event);

static BOOL uploading;
static BOOL cut;
static NSString *title, *subtitle;
static int64_t bytes_done, bytes_total;

static UIBackgroundTaskIdentifier spare;
/// The continued task running, and the identifier of one asked for that iOS
/// hasn't started yet.
static BGContinuedProcessingTask *task API_AVAILABLE(ios(26.0));
static NSString *asked;
/// iOS won't give this copy of the app any (the simulator, or one signed
/// under another identifier): it isn't asked again.
static BOOL never;

/// What iOS woke the app with, for the automatic copy, until it is over.
static BGTask *waking;

static BOOL continued(void) {
  if (@available(iOS 26.0, *)) return task != nil;
  return NO;
}

/// iOS lets the app go on behind for longer than its seconds.
static BOOL granted(void) { return continued() || waking; }

static void end_spare(void) {
  if (spare != UIBackgroundTaskInvalid) [UIApplication.sharedApplication endBackgroundTask:spare];
  spare = UIBackgroundTaskInvalid;
}

/// No more time behind: what was going up goes back to the queue, and the
/// queue to disk, before iOS stops the app.
static void cut_now(void) {
  if (!uploading || cut) return;
  cut = YES;
  tell(CumuloCut);
}

static void take_spare(void) {
  if (spare != UIBackgroundTaskInvalid) return;
  spare = [UIApplication.sharedApplication beginBackgroundTaskWithName:@"Subidas"
                                                     expirationHandler:^{
                                                       if (!granted()) cut_now();
                                                       end_spare();
                                                     }];
}

/// The screen stays on while they go up only if nothing else lets them go on
/// with it off.
static void awake(void) { cumulo_keep_awake(uploading && !continued()); }

static void show_progress(void) {
  if (@available(iOS 26.0, *)) {
    if (!task) return;
    task.progress.totalUnitCount = MAX(bytes_total, 1);
    task.progress.completedUnitCount = MIN(bytes_done, bytes_total);
    if (![task.subtitle isEqualToString:subtitle]) [task updateTitle:title subtitle:subtitle];
  }
}

/// iOS (or the user, from the lock screen) ends the continued task `over`.
static void continued_over(BGContinuedProcessingTask *over) API_AVAILABLE(ios(26.0)) {
  if (task == over) {
    task = nil;
    // In sight they need no permission to go on.
    if (!granted() && UIApplication.sharedApplication.applicationState == UIApplicationStateBackground) {
      cut_now();
      end_spare();
    }
    awake();
  }
  [over setTaskCompletedWithSuccess:NO];
}

static void continued_starts(BGContinuedProcessingTask *started) API_AVAILABLE(ios(26.0)) {
  if (![asked isEqualToString:started.identifier] || !uploading) {
    [started setTaskCompletedWithSuccess:YES];
    return;
  }
  asked = nil;
  task = started;
  __weak BGContinuedProcessingTask *itself = started;
  started.expirationHandler = ^{
    BGContinuedProcessingTask *over = itself;
    on_main(^{
      continued_over(over);
    });
  };
  show_progress();
  awake();
  // It was waiting its turn when the seconds ran out.
  if (cut) {
    cut = NO;
    tell(CumuloGoOn);
  }
}

/// The identifiers this app may ask for (Info.plist), less their asterisk.
/// AltStore and SideStore sign it under another name, and iOS then turns
/// them down: the seconds are what is left.
static NSString *task_prefix(void) {
  NSArray *permitted = [NSBundle.mainBundle objectForInfoDictionaryKey:@"BGTaskSchedulerPermittedIdentifiers"];
  NSString *first = [permitted isKindOfClass:NSArray.class] ? permitted.firstObject : nil;
  return [first isKindOfClass:NSString.class] && [first hasSuffix:@".*"] ? [first substringToIndex:first.length - 1]
                                                                          : nil;
}

/// Ask iOS for `request`, and hear why not if it won't. iOS asks for it not
/// to be sent from the main thread.
static void submit(BGTaskRequest *request, void (^answered)(NSError *)) {
  BGTaskScheduler *scheduler = BGTaskScheduler.sharedScheduler;
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    void (^heard)(NSError *) = ^(NSError *error) {
      if (error) {
        on_main(^{
          answered(error);
        });
      }
    };
    if (@available(iOS 27.0, *)) {
      [scheduler submitTaskRequest:request completionHandler:heard];
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
      NSError *error = nil;
      if (![scheduler submitTaskRequest:request error:&error]) heard(error);
#pragma clang diagnostic pop
    }
  });
}

static void not_granted(NSString *identifier, NSError *error) {
  if (![asked isEqualToString:identifier]) return;
  asked = nil;
  never = error.code == BGTaskSchedulerErrorCodeUnavailable || error.code == BGTaskSchedulerErrorCodeNotPermitted;
  NSLog(@"Cúmulo: no continued task: %@", error);
}

static void ask_to_go_on(void) {
  if (@available(iOS 26.0, *)) {
    if (never || !uploading || task || asked) return;
    if (UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
    // A handler is for one identifier and is never taken back: a new one of
    // each for each time.
    NSString *identifier = [task_prefix() stringByAppendingString:NSUUID.UUID.UUIDString];
    BGTaskScheduler *scheduler = BGTaskScheduler.sharedScheduler;
    if (!identifier || ![scheduler registerForTaskWithIdentifier:identifier
                                                      usingQueue:dispatch_get_main_queue()
                                                   launchHandler:^(BGTask *started) {
                                                     continued_starts((BGContinuedProcessingTask *)started);
                                                   }]) {
      never = YES;
      return;
    }
    asked = identifier;
    BGContinuedProcessingTaskRequest *request =
        [[BGContinuedProcessingTaskRequest alloc] initWithIdentifier:identifier title:title subtitle:subtitle];
    submit(request, ^(NSError *error) {
      not_granted(identifier, error);
    });
  }
}

// ---------- Woken now and then ----------
//
// The automatic copy of the photos (ios_backup.rs) asks iOS to open the app
// behind now and then: for some seconds, whenever it sees fit, and for some
// minutes, usually with the iPhone charging and not in use. When, and whether
// it does, is up to iOS: never if the user closed the app from the switcher.

static NSString *const Brief = @"es.dabi.o2cloud.copia.breve";
static NSString *const Long = @"es.dabi.o2cloud.copia.larga";

/// The copy is on.
static BOOL wanted;

/// Ask for the next time, or for none. One asked for takes the place of the
/// one there was.
static void plan(void) {
  if (!wanted) {
    [BGTaskScheduler.sharedScheduler cancelTaskRequestWithIdentifier:Brief];
    [BGTaskScheduler.sharedScheduler cancelTaskRequestWithIdentifier:Long];
    return;
  }
  NSDate *soon = [NSDate dateWithTimeIntervalSinceNow:15 * 60];
  BGAppRefreshTaskRequest *brief = [[BGAppRefreshTaskRequest alloc] initWithIdentifier:Brief];
  brief.earliestBeginDate = soon;
  BGProcessingTaskRequest *longer = [[BGProcessingTaskRequest alloc] initWithIdentifier:Long];
  longer.earliestBeginDate = soon;
  longer.requiresNetworkConnectivity = YES;
  for (BGTaskRequest *request in @[ brief, longer ]) {
    submit(request, ^(NSError *error) {
      NSLog(@"Cúmulo: iOS won't wake it (%@): %@", request.identifier, error);
    });
  }
}

/// What iOS woke the app with is over: it is done, or iOS wants it back.
static void waking_over(BGTask *over, BOOL whole) {
  if (!over || waking != over) return;
  waking = nil;
  if (!granted() && UIApplication.sharedApplication.applicationState == UIApplicationStateBackground) {
    cut_now();
    end_spare();
  }
  [over setTaskCompletedWithSuccess:whole];
}

static void woken(BGTask *started) {
  plan();
  __weak BGTask *itself = started;
  started.expirationHandler = ^{
    BGTask *over = itself;
    on_main(^{
      if (tell && over && waking == over) tell(CumuloAsleep);
      waking_over(over, NO);
    });
  };
  // The one with minutes goes before the one with seconds.
  if (waking && ![started isKindOfClass:BGProcessingTask.class]) {
    [started setTaskCompletedWithSuccess:YES];
    return;
  }
  BGTask *before = waking;
  waking = started;
  [before setTaskCompletedWithSuccess:YES];
  cut = NO;
  // Else the app is still opening: `cumulo_uploads_prepare` says it.
  if (tell) tell(CumuloWoken);
}

/// Say what iOS may wake the app for: before it is done opening.
void cumulo_backup_register(void) {
  for (NSString *identifier in @[ Brief, Long ]) {
    if (![BGTaskScheduler.sharedScheduler registerForTaskWithIdentifier:identifier
                                                             usingQueue:dispatch_get_main_queue()
                                                          launchHandler:^(BGTask *started) {
                                                            woken(started);
                                                          }]) {
      NSLog(@"Cúmulo: iOS won't wake it for %@", identifier);
    }
  }
}

/// Whether the copy is on, from now on.
void cumulo_backup_wanted(bool on) {
  on_main(^{
    wanted = on;
    plan();
  });
}

/// The app is done with what iOS woke it for.
void cumulo_backup_over(bool whole) {
  on_main(^{
    waking_over(waking, whole);
  });
}

/// Hear, from now on, of what iOS does with the app.
void cumulo_uploads_prepare(void (*event)(int)) {
  tell = event;
  spare = UIBackgroundTaskInvalid;
  // One asked for by a copy of the app that is gone.
  [BGTaskScheduler.sharedScheduler cancelAllTaskRequests];
  [NSNotificationCenter.defaultCenter addObserverForName:UIApplicationDidBecomeActiveNotification
                                                  object:nil
                                                   queue:NSOperationQueue.mainQueue
                                              usingBlock:^(__unused NSNotification *note) {
                                                cut = NO;
                                                if (uploading) take_spare();
                                                tell(CumuloInSight);
                                                ask_to_go_on();
                                              }];
  [NSNotificationCenter.defaultCenter addObserverForName:UIApplicationDidEnterBackgroundNotification
                                                  object:nil
                                                   queue:NSOperationQueue.mainQueue
                                              usingBlock:^(__unused NSNotification *note) {
                                                if (wanted) plan();
                                              }];
  // It was opened for this.
  if (waking) tell(CumuloWoken);
}

/// There are uploads under way.
void cumulo_uploads_begin(const char *shown_title, const char *shown_subtitle) {
  NSString *first = @(shown_title), *second = @(shown_subtitle);
  on_main(^{
    title = first;
    subtitle = second;
    bytes_done = bytes_total = 0;
    uploading = YES;
    cut = NO;
    take_spare();
    ask_to_go_on();
    awake();
  });
}

void cumulo_uploads_progress(int64_t done, int64_t total, const char *shown_subtitle) {
  NSString *shown = @(shown_subtitle);
  on_main(^{
    if (!uploading) return;
    bytes_done = done;
    bytes_total = total;
    subtitle = shown;
    show_progress();
  });
}

/// There are none any more: they are all up (`whole`), or wait for something
/// that isn't iOS's.
void cumulo_uploads_end(bool whole) {
  on_main(^{
    // Cut, and a task still waiting its turn: they go on if it comes.
    if (cut && asked) return;
    uploading = NO;
    if (@available(iOS 26.0, *)) {
      if (asked) [BGTaskScheduler.sharedScheduler cancelTaskRequestWithIdentifier:asked];
      asked = nil;
      [task setTaskCompletedWithSuccess:whole];
      task = nil;
    }
    end_spare();
    awake();
  });
}
