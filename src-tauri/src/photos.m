// PhotoKit bridge for the "Subir desde Fotos" view, and for the photos chosen
// on an iPhone (uploads_ios.m has its picker): the same originals, under the
// same names, from either.
//
// The app is the process macOS asks for Photos access, so everything runs in
// this process instead of in a helper binary. Rust calls the C functions
// below; strings returned here are malloc'd and must be released with
// o2_photos_free.

#import <Foundation/Foundation.h>
#import <TargetConditionals.h>
#if TARGET_OS_IOS
#import <UIKit/UIKit.h>
#else
#import <AppKit/AppKit.h>
#endif
#import <Photos/Photos.h>

#include <stdlib.h>
#include <string.h>

typedef void (*O2PhotosProgressCallback)(
    void *context,
    unsigned long long bytes_written,
    unsigned long long bytes_total
);

/// One PhotoKit data request. It is registered before PhotoKit is asked to
/// start it, so a cancellation that comes first isn't lost: `cancelled` is
/// then acted on as soon as the request has an identifier.
@interface O2PhotosRequest : NSObject
@property(nonatomic) BOOL started;
@property(nonatomic) BOOL finished;
@property(nonatomic) BOOL cancelled;
@property(nonatomic) PHAssetResourceDataRequestID identifier;
@end

@implementation O2PhotosRequest
@end

/// Cancel `request` now if PhotoKit has it, else when it has (see above).
/// Returns whether there was a request still to cancel.
static BOOL O2PhotosCancelRequest(O2PhotosRequest *request) {
    @synchronized (request) {
        if (request.finished) {
            return NO;
        }
        request.cancelled = YES;
        if (request.started) {
            [[PHAssetResourceManager defaultManager] cancelDataRequest:request.identifier];
        }
        return YES;
    }
}

/// Active PhotoKit data requests, keyed by the transfer ID, so the UI can
/// cancel an iCloud download that is taking too long. Also the lock for it.
static NSMutableDictionary<NSString *, O2PhotosRequest *> *O2PhotosRequests(void) {
    static NSMutableDictionary<NSString *, O2PhotosRequest *> *requests = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        requests = [NSMutableDictionary dictionary];
    });
    return requests;
}

enum {
    O2PhotosStatusNotDetermined = 0,
    O2PhotosStatusRestricted = 1,
    O2PhotosStatusDenied = 2,
    O2PhotosStatusAuthorized = 3,
    O2PhotosStatusLimited = 4,
};

static int O2PhotosMapStatus(PHAuthorizationStatus status) {
    switch (status) {
        case PHAuthorizationStatusNotDetermined:
            return O2PhotosStatusNotDetermined;
        case PHAuthorizationStatusRestricted:
            return O2PhotosStatusRestricted;
        case PHAuthorizationStatusDenied:
            return O2PhotosStatusDenied;
        case PHAuthorizationStatusAuthorized:
            return O2PhotosStatusAuthorized;
        case PHAuthorizationStatusLimited:
            return O2PhotosStatusLimited;
        default:
            return -1;
    }
}

static PHAuthorizationStatus O2PhotosCurrentStatus(void) {
    if (@available(macOS 11.0, *)) {
        return [PHPhotoLibrary authorizationStatusForAccessLevel:PHAccessLevelReadWrite];
    }
    return [PHPhotoLibrary authorizationStatus];
}

static BOOL O2PhotosHasAccess(void) {
    PHAuthorizationStatus status = O2PhotosCurrentStatus();
    return status == PHAuthorizationStatusAuthorized || status == PHAuthorizationStatusLimited;
}

static char *O2PhotosCopyString(NSString *value) {
    if (value == nil) {
        return NULL;
    }
    const char *utf8 = value.UTF8String;
    if (utf8 == NULL) {
        return NULL;
    }
    return strdup(utf8);
}

static NSString *O2PhotosJSONString(id object) {
    NSError *error = nil;
    NSData *data = [NSJSONSerialization dataWithJSONObject:object options:0 error:&error];
    if (data == nil) {
        return nil;
    }
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
}

static char *O2PhotosJSONError(NSString *message) {
    NSString *text = message ?: @"Error desconocido de Fotos";
    NSString *json = O2PhotosJSONString(@{@"error": text});
    return O2PhotosCopyString(json ?: text);
}

/// 4 = the original full-size video, 3 = the current video, and so on.
/// The name and the size of a PHAsset come from its resource, not from the
/// asset itself: PHAssetResource exposes the original filename, and macOS
/// also exposes the original byte size through its `fileSize` key.
static NSInteger O2PhotosResourceRank(PHAssetResourceType type) {
    switch (type) {
        case PHAssetResourceTypeFullSizeVideo:
            return 4;
        case PHAssetResourceTypeVideo:
            return 3;
        case PHAssetResourceTypeFullSizePhoto:
            return 2;
        case PHAssetResourceTypePhoto:
            return 1;
        default:
            return 0;
    }
}

static unsigned long long O2PhotosResourceSize(PHAssetResource *resource) {
    if (resource == nil) {
        return 0;
    }
    @try {
        id value = [resource valueForKey:@"fileSize"];
        if ([value isKindOfClass:[NSNumber class]]) {
            long long size = [value longLongValue];
            if (size > 0) {
                return (unsigned long long)size;
            }
        }
    } @catch (NSException *exception) {
        // The key is undocumented; treat it as unknown if macOS stops
        // exposing it.
    }
    return 0;
}

static PHAssetResource *O2PhotosBestResource(PHAsset *asset) {
    NSArray<PHAssetResource *> *resources = [PHAssetResource assetResourcesForAsset:asset];
    PHAssetResource *best = nil;
    NSInteger bestRank = -1;
    unsigned long long bestSize = 0;

    for (PHAssetResource *resource in resources) {
        NSInteger rank = O2PhotosResourceRank(resource.type);
        if (rank == 0) {
            continue;
        }
        unsigned long long size = O2PhotosResourceSize(resource);
        if (rank > bestRank || (rank == bestRank && size > bestSize)) {
            best = resource;
            bestRank = rank;
            bestSize = size;
        }
    }

    // Unusual resources (audio, adjustments, paired Live Photo videos) still
    // have an original file. Fall back to the largest one.
    if (best == nil) {
        for (PHAssetResource *resource in resources) {
            unsigned long long size = O2PhotosResourceSize(resource);
            if (size > bestSize) {
                best = resource;
                bestSize = size;
            }
        }
    }
    return best;
}

/// When `resource` is the render of an edited item (always named
/// `FullSizeRender.<ext>`), the unedited original's filename, for the app to
/// upload it under (see `PhotoAsset::name_after_original` in photos.rs).
static NSString *O2PhotosOriginalName(PHAsset *asset, PHAssetResource *resource) {
    PHAssetResourceType original;
    if (resource.type == PHAssetResourceTypeFullSizePhoto) {
        original = PHAssetResourceTypePhoto;
    } else if (resource.type == PHAssetResourceTypeFullSizeVideo) {
        original = PHAssetResourceTypeVideo;
    } else {
        return nil;
    }
    for (PHAssetResource *candidate in [PHAssetResource assetResourcesForAsset:asset]) {
        if (candidate.type == original && candidate.originalFilename.length > 0) {
            return candidate.originalFilename;
        }
    }
    return nil;
}

static NSDictionary *O2PhotosAssetDictionaryWithResource(
    PHAsset *asset,
    PHAssetResource *resource
) {
    NSString *original_name = O2PhotosOriginalName(asset, resource);
    NSString *name = resource.originalFilename;
    if (name.length == 0) {
        name = asset.localIdentifier.lastPathComponent;
    }
    if (name.length == 0) {
        name = @"archivo";
    }

    long long date = 0;
    if (asset.creationDate != nil) {
        date = (long long)llround(asset.creationDate.timeIntervalSince1970 * 1000.0);
    }

    NSString *media_type = @"other";
    if (asset.mediaType == PHAssetMediaTypeVideo) {
        media_type = @"video";
    } else if (asset.mediaType == PHAssetMediaTypeImage) {
        media_type = @"photo";
    }

    return @{
        @"id": asset.localIdentifier ?: @"",
        @"name": name,
        @"size": @(O2PhotosResourceSize(resource)),
        @"date": date > 0 ? @(date) : [NSNull null],
        @"duration": @(asset.mediaType == PHAssetMediaTypeVideo ? asset.duration : 0.0),
        @"media_type": media_type,
        @"width": @(asset.pixelWidth),
        @"height": @(asset.pixelHeight),
        @"original_name": original_name ?: [NSNull null],
    };
}

static NSDictionary *O2PhotosAssetDictionary(PHAsset *asset) {
    return O2PhotosAssetDictionaryWithResource(asset, O2PhotosBestResource(asset));
}

/// The secondary files of an asset, uploaded next to its primary one
/// (the best resource, see `O2PhotosBestResource`):
///   1 = the video of a Live Photo (`PairedVideo`; `FullSizePairedVideo`
///       when the item was edited, to go with the edited photo),
///   2 = the other file of a RAW+JPEG pair (`AlternatePhoto`, the RAW).
/// Looked up by kind, not by position, so a listing and the export that
/// follows agree whatever order PhotoKit returns the resources in.
enum {
    O2PhotosKindPrimary = 0,
    O2PhotosKindPairedVideo = 1,
    O2PhotosKindRaw = 2,
};

static PHAssetResource *O2PhotosExtraResource(PHAsset *asset, int kind) {
    PHAssetResource *best = nil;
    NSInteger bestRank = -1;
    unsigned long long bestSize = 0;
    for (PHAssetResource *resource in [PHAssetResource assetResourcesForAsset:asset]) {
        NSInteger rank = -1;
        if (kind == O2PhotosKindPairedVideo) {
            if (resource.type == PHAssetResourceTypeFullSizePairedVideo) {
                rank = 2;
            } else if (resource.type == PHAssetResourceTypePairedVideo) {
                rank = 1;
            }
        } else if (kind == O2PhotosKindRaw) {
            if (resource.type == PHAssetResourceTypeAlternatePhoto) {
                rank = 1;
            }
        }
        if (rank < 0) {
            continue;
        }
        unsigned long long size = O2PhotosResourceSize(resource);
        if (rank > bestRank || (rank == bestRank && size > bestSize)) {
            best = resource;
            bestRank = rank;
            bestSize = size;
        }
    }
    return best;
}

/// The resource to export: the primary one, or a secondary `kind`.
static PHAssetResource *O2PhotosResourceOfKind(PHAsset *asset, int kind) {
    if (kind == O2PhotosKindPrimary) {
        return O2PhotosBestResource(asset);
    }
    return O2PhotosExtraResource(asset, kind);
}

/// Like `O2PhotosOriginalName`, for the render of an edited Live Photo's
/// video (`FullSizeRender.mov`): the unedited video's filename.
static NSString *O2PhotosExtraOriginalName(PHAsset *asset, PHAssetResource *resource) {
    if (resource.type != PHAssetResourceTypeFullSizePairedVideo) {
        return nil;
    }
    for (PHAssetResource *candidate in [PHAssetResource assetResourcesForAsset:asset]) {
        if (candidate.type == PHAssetResourceTypePairedVideo && candidate.originalFilename.length > 0) {
            return candidate.originalFilename;
        }
    }
    return nil;
}

/// The secondary files an asset has: `{"extras":[{"kind","name","size",
/// "original_name"}]}`. Empty for most items.
char *o2_photos_extras_json(const char *identifier) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (identifier == NULL) {
            return O2PhotosJSONError(@"Falta el identificador del elemento de Fotos.");
        }
        NSString *local_identifier = [NSString stringWithUTF8String:identifier];
        PHFetchResult<PHAsset *> *result =
            [PHAsset fetchAssetsWithLocalIdentifiers:@[local_identifier] options:nil];
        PHAsset *asset = result.firstObject;
        if (asset == nil) {
            return O2PhotosJSONError(@"Ese elemento ya no está en la biblioteca de Fotos.");
        }
        NSMutableArray<NSDictionary *> *extras = [NSMutableArray array];
        for (int kind = O2PhotosKindPairedVideo; kind <= O2PhotosKindRaw; kind++) {
            PHAssetResource *resource = O2PhotosExtraResource(asset, kind);
            if (resource == nil || resource.originalFilename.length == 0) {
                continue;
            }
            NSString *original_name = O2PhotosExtraOriginalName(asset, resource);
            [extras addObject:@{
                @"kind": @(kind),
                @"name": resource.originalFilename,
                @"size": @(O2PhotosResourceSize(resource)),
                @"original_name": original_name ?: [NSNull null],
            }];
        }
        return O2PhotosCopyString(O2PhotosJSONString(@{@"extras": extras}));
    }
}

int o2_photos_authorization_status(void) {
    return O2PhotosMapStatus(O2PhotosCurrentStatus());
}

int o2_photos_request_access(void) {
    dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
    __block int result = -1;

    // The permission alert is UI: PhotoKit expects this call on the main
    // thread. The Rust command runs it on a worker, so hop to the main queue
    // and block that worker until the user answers.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (@available(macOS 11.0, *)) {
            [PHPhotoLibrary requestAuthorizationForAccessLevel:PHAccessLevelReadWrite
                                                      handler:^(PHAuthorizationStatus status) {
                result = O2PhotosMapStatus(status);
                dispatch_semaphore_signal(semaphore);
            }];
        } else {
            [PHPhotoLibrary requestAuthorization:^(PHAuthorizationStatus status) {
                result = O2PhotosMapStatus(status);
                dispatch_semaphore_signal(semaphore);
            }];
        }
    });

    // Do not leave the button on "Comprobando…" forever if macOS never
    // presents the alert.
    if (dispatch_semaphore_wait(
            semaphore,
            dispatch_time(DISPATCH_TIME_NOW, 120 * NSEC_PER_SEC)
        ) != 0) {
        return -1;
    }
    return result;
}

char *o2_photos_albums_json(void) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        PHFetchOptions *options = [[PHFetchOptions alloc] init];
        options.sortDescriptors = @[
            [NSSortDescriptor sortDescriptorWithKey:@"localizedTitle" ascending:YES],
        ];
        PHFetchResult<PHAssetCollection *> *collections =
            [PHAssetCollection fetchAssetCollectionsWithType:PHAssetCollectionTypeAlbum
                                                      subtype:PHAssetCollectionSubtypeAny
                                                      options:options];
        NSMutableArray<NSDictionary *> *albums = [NSMutableArray array];
        for (PHAssetCollection *album in collections) {
            NSString *title = album.localizedTitle;
            if (title.length == 0) {
                continue;
            }
            [albums addObject:@{
                @"id": album.localIdentifier ?: @"",
                @"title": title,
            }];
        }
        return O2PhotosCopyString(O2PhotosJSONString(@{@"albums": albums}));
    }
}

char *o2_photos_thumbnail_json(const char *identifier, int size) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (identifier == NULL) {
            return O2PhotosJSONError(@"Falta el identificador del elemento de Fotos.");
        }
        NSString *local_identifier = [NSString stringWithUTF8String:identifier];
        PHFetchResult<PHAsset *> *result =
            [PHAsset fetchAssetsWithLocalIdentifiers:@[local_identifier] options:nil];
        PHAsset *asset = result.firstObject;
        if (asset == nil) {
            return O2PhotosJSONError(@"Ese elemento ya no está en la biblioteca de Fotos.");
        }
        if (size <= 0) {
            size = 64;
        }

        PHImageRequestOptions *options = [[PHImageRequestOptions alloc] init];
        options.synchronous = YES;
        options.resizeMode = PHImageRequestOptionsResizeModeFast;
        options.deliveryMode = PHImageRequestOptionsDeliveryModeFastFormat;
        // A thumbnail must not wait for an iCloud download.
        options.networkAccessAllowed = NO;

        __block NSData *jpeg = nil;
#if TARGET_OS_IOS
        [[PHImageManager defaultManager]
            requestImageForAsset:asset
                       targetSize:CGSizeMake(size, size)
                      contentMode:PHImageContentModeAspectFill
                          options:options
                    resultHandler:^(UIImage *image, __unused NSDictionary *info) {
            if (image != nil) {
                jpeg = UIImageJPEGRepresentation(image, 0.7);
            }
        }];
#else
        [[PHImageManager defaultManager]
            requestImageForAsset:asset
                       targetSize:NSMakeSize(size, size)
                      contentMode:PHImageContentModeAspectFill
                          options:options
                    resultHandler:^(NSImage *image, __unused NSDictionary *info) {
            if (image == nil) {
                return;
            }
            NSBitmapImageRep *rep =
                [[NSBitmapImageRep alloc] initWithData:image.TIFFRepresentation];
            if (rep != nil) {
                jpeg = [rep representationUsingType:NSBitmapImageFileTypeJPEG
                                         properties:@{NSImageCompressionFactor : @0.7}];
            }
        }];
#endif
        if (jpeg == nil) {
            return O2PhotosJSONError(@"No hay miniatura disponible para este elemento.");
        }
        NSString *base64 = [jpeg base64EncodedStringWithOptions:0];
        return O2PhotosCopyString(O2PhotosJSONString(@{@"data": base64}));
    }
}

/// The Unix-second bounds equivalent to the rounded-millisecond date filter
/// (the listed date is `llround(timeIntervalSince1970 * 1000)`):
///   start_ms <= llround(t * 1000)  is  t >= start_seconds,
///   llround(t * 1000) <= end_ms    is  t <  end_seconds.
/// Exported so the Rust tests can check the boundaries without PhotoKit.
void o2_photos_date_filter_bounds(
    long long start_ms,
    long long end_ms,
    double *start_seconds,
    double *end_seconds
) {
    if (start_seconds != NULL) {
        *start_seconds = ((double)start_ms - 0.5) / 1000.0;
    }
    if (end_seconds != NULL) {
        *end_seconds = ((double)end_ms + 0.5) / 1000.0;
    }
}

/// The filters PhotoKit can evaluate itself, as a predicate for
/// `PHFetchOptions`. `include_media_type` is for album fetches: the global
/// image/video fetch already uses `fetchAssetsWithMediaType:`.
///
/// `favorite` is the Objective-C property key (`isFavorite` is its getter;
/// PhotoKit has rejected that spelling on some macOS versions).
static NSPredicate *O2PhotosAssetPredicate(
    int media_type,
    int favorites_only,
    long long start_ms,
    long long end_ms,
    BOOL include_media_type
) {
    NSMutableArray<NSPredicate *> *predicates = [NSMutableArray array];
    if (include_media_type &&
        (media_type == PHAssetMediaTypeImage || media_type == PHAssetMediaTypeVideo)) {
        [predicates addObject:[NSPredicate predicateWithFormat:@"mediaType == %d", media_type]];
    }
    if (favorites_only) {
        [predicates addObject:[NSPredicate predicateWithFormat:@"favorite == YES"]];
    }
    double start_seconds = 0;
    double end_seconds = 0;
    o2_photos_date_filter_bounds(start_ms, end_ms, &start_seconds, &end_seconds);
    if (start_ms > 0) {
        NSDate *start = [NSDate dateWithTimeIntervalSince1970:start_seconds];
        [predicates addObject:[NSPredicate predicateWithFormat:@"creationDate >= %@", start]];
    }
    if (end_ms > 0) {
        NSDate *end = [NSDate dateWithTimeIntervalSince1970:end_seconds];
        [predicates addObject:[NSPredicate predicateWithFormat:@"creationDate < %@", end]];
    }
    if (predicates.count == 0) {
        return nil;
    }
    if (predicates.count == 1) {
        return predicates.firstObject;
    }
    return [NSCompoundPredicate andPredicateWithSubpredicates:predicates];
}

/// Fetches the candidate assets in the same order and with the same hidden and
/// burst rules as before. With `use_predicate`, the filters PhotoKit supports
/// are part of the fetch; a nil `album` means the whole library (or one media
/// type of it).
static PHFetchResult<PHAsset *> *O2PhotosFetchAssets(
    PHAssetCollection *album,
    int media_type,
    int favorites_only,
    long long start_ms,
    long long end_ms,
    BOOL use_predicate
) {
    PHFetchOptions *options = [[PHFetchOptions alloc] init];
    options.sortDescriptors = @[
        [NSSortDescriptor sortDescriptorWithKey:@"creationDate" ascending:NO],
    ];
    options.includeHiddenAssets = NO;
    options.includeAllBurstAssets = NO;
    if (use_predicate) {
        options.predicate = O2PhotosAssetPredicate(
            media_type,
            favorites_only,
            start_ms,
            end_ms,
            album != nil
        );
    }
    if (album != nil) {
        return [PHAsset fetchAssetsInAssetCollection:album options:options];
    }
    if (media_type == PHAssetMediaTypeImage || media_type == PHAssetMediaTypeVideo) {
        return [PHAsset fetchAssetsWithMediaType:(PHAssetMediaType)media_type options:options];
    }
    return [PHAsset fetchAssetsWithOptions:options];
}

/// The same filters as `O2PhotosAssetPredicate`, for the fallback path and the
/// exact size scan when `min_size > 0`.
static BOOL O2PhotosAssetMatchesFilters(
    PHAsset *asset,
    int media_type,
    int favorites_only,
    long long start_ms,
    long long end_ms
) {
    if (media_type == PHAssetMediaTypeImage || media_type == PHAssetMediaTypeVideo) {
        if (asset.mediaType != (PHAssetMediaType)media_type) {
            return NO;
        }
    }
    if (favorites_only && !asset.favorite) {
        return NO;
    }
    if (start_ms > 0 || end_ms > 0) {
        if (asset.creationDate == nil) {
            return NO;
        }
        long long date_ms =
            (long long)llround(asset.creationDate.timeIntervalSince1970 * 1000.0);
        if (start_ms > 0 && date_ms < start_ms) {
            return NO;
        }
        if (end_ms > 0 && date_ms > end_ms) {
            return NO;
        }
    }
    return YES;
}

/// The slice of `total` matching assets that page `offset`/`limit` returns:
/// assets `[*start, *start + *count)` and whether more follow. Used by the
/// fast path; exported so the Rust tests can check it without PhotoKit.
void o2_photos_page_bounds(
    unsigned long long total,
    unsigned int offset,
    unsigned int limit,
    unsigned long long *start,
    unsigned long long *count,
    int *truncated
) {
    unsigned long long page_start = offset < total ? offset : total;
    unsigned long long remaining = total - page_start;
    unsigned long long page_count = limit < remaining ? limit : remaining;
    if (start != NULL) {
        *start = page_start;
    }
    if (count != NULL) {
        *count = page_count;
    }
    if (truncated != NULL) {
        *truncated = total > page_start + page_count ? 1 : 0;
    }
}

char *o2_photos_list_json(
    int media_type,
    unsigned long long min_size,
    unsigned int limit,
    unsigned int offset,
    const char *album_id,
    int favorites_only,
    long long start_ms,
    long long end_ms
) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (limit == 0) {
            limit = 10000;
        }

        NSString *album_identifier = nil;
        if (album_id != NULL) {
            album_identifier = [NSString stringWithUTF8String:album_id];
        }
        PHAssetCollection *album = nil;
        if (album_identifier.length > 0) {
            PHFetchResult<PHAssetCollection *> *collections =
                [PHAssetCollection fetchAssetCollectionsWithLocalIdentifiers:@[album_identifier]
                                                                      options:nil];
            album = collections.firstObject;
        }

        // PhotoKit evaluates media type, favorites and creation date in the
        // fetch, so `count` is already the exact total and `objectAtIndex:`
        // only loads the requested page. If an OS version rejects the
        // predicate (it raises NSInvalidArgumentException for unsupported
        // keys), fall back to scanning with the same filters in the loop.
        PHFetchResult<PHAsset *> *fetch = nil;
        BOOL filters_in_fetch = YES;
        @try {
            fetch = O2PhotosFetchAssets(album, media_type, favorites_only, start_ms, end_ms, YES);
        } @catch (NSException *exception) {
            filters_in_fetch = NO;
        }
        if (fetch == nil) {
            filters_in_fetch = NO;
            fetch = O2PhotosFetchAssets(album, media_type, favorites_only, start_ms, end_ms, NO);
        }

        NSMutableArray<NSDictionary *> *assets = [NSMutableArray array];
        NSUInteger total = 0;
        BOOL truncated = NO;

        if (min_size == 0 && filters_in_fetch) {
            total = fetch.count;
            unsigned long long page_start = 0;
            unsigned long long page_count = 0;
            int page_truncated = 0;
            o2_photos_page_bounds(
                (unsigned long long)total,
                offset,
                limit,
                &page_start,
                &page_count,
                &page_truncated
            );
            for (unsigned long long index = 0; index < page_count; index++) {
                @autoreleasepool {
                    PHAsset *asset = [fetch objectAtIndex:(NSUInteger)(page_start + index)];
                    if (asset != nil) {
                        [assets addObject:O2PhotosAssetDictionary(asset)];
                    }
                }
            }
            truncated = page_truncated ? YES : NO;
        } else {
            // `min_size` compares the original resource size, which PhotoKit
            // does not expose in fetch predicates: with it, every matching
            // asset has to be scanned to keep `total` and `truncated` exact.
            // Only the page's items build a full dictionary. This path also
            // covers the predicate fallback above.
            NSUInteger count = fetch.count;
            for (NSUInteger index = 0; index < count; index++) {
                @autoreleasepool {
                    PHAsset *asset = [fetch objectAtIndex:index];
                    if (!O2PhotosAssetMatchesFilters(
                            asset,
                            media_type,
                            favorites_only,
                            start_ms,
                            end_ms
                        )) {
                        continue;
                    }
                    PHAssetResource *resource = nil;
                    // Unknown sizes (0) are kept: the caller may still show them.
                    if (min_size > 0) {
                        resource = O2PhotosBestResource(asset);
                        unsigned long long size = O2PhotosResourceSize(resource);
                        if (size > 0 && size < min_size) {
                            continue;
                        }
                    }
                    total++;
                    if (total <= (NSUInteger)offset) {
                        continue;
                    }
                    if (assets.count < limit) {
                        if (resource == nil) {
                            resource = O2PhotosBestResource(asset);
                        }
                        [assets addObject:O2PhotosAssetDictionaryWithResource(asset, resource)];
                    }
                }
            }
            truncated = total > (unsigned long long)offset + assets.count;
        }

        return O2PhotosCopyString(O2PhotosJSONString(@{
            @"assets": assets,
            @"total": @(total),
            @"truncated": @(truncated),
        }));
    }
}

/// What PhotoKit says of an asset without reading its resources: cheap for
/// any number of assets. `modified` (Unix ms, 0 when unknown) changes when
/// the item is edited, which is what tells the app's cache (photos.rs) that
/// the name and size it kept are stale.
static NSDictionary *O2PhotosCheapDictionary(PHAsset *asset) {
    long long date = 0;
    if (asset.creationDate != nil) {
        date = (long long)llround(asset.creationDate.timeIntervalSince1970 * 1000.0);
    }
    long long modified = 0;
    if (asset.modificationDate != nil) {
        modified = (long long)llround(asset.modificationDate.timeIntervalSince1970 * 1000.0);
    }
    NSString *media_type = @"other";
    if (asset.mediaType == PHAssetMediaTypeVideo) {
        media_type = @"video";
    } else if (asset.mediaType == PHAssetMediaTypeImage) {
        media_type = @"photo";
    }
    return @{
        @"id": asset.localIdentifier ?: @"",
        @"modified": @(modified),
        @"date": date > 0 ? @(date) : [NSNull null],
        @"duration": @(asset.mediaType == PHAssetMediaTypeVideo ? asset.duration : 0.0),
        @"media_type": media_type,
        @"width": @(asset.pixelWidth),
        @"height": @(asset.pixelHeight),
    };
}

/// A page of the same fetch as `o2_photos_list_json`'s fast path, without
/// names or sizes (those need the asset's resources, the slow part; see
/// `o2_photos_details_json`). `{"fallback": true}` when this macOS rejects
/// the fetch's predicate: the caller then lists with `o2_photos_list_json`.
char *o2_photos_page_json(
    int media_type,
    unsigned int limit,
    unsigned int offset,
    const char *album_id,
    int favorites_only,
    long long start_ms,
    long long end_ms
) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (limit == 0) {
            limit = 10000;
        }
        NSString *album_identifier = nil;
        if (album_id != NULL) {
            album_identifier = [NSString stringWithUTF8String:album_id];
        }
        PHAssetCollection *album = nil;
        if (album_identifier.length > 0) {
            PHFetchResult<PHAssetCollection *> *collections =
                [PHAssetCollection fetchAssetCollectionsWithLocalIdentifiers:@[album_identifier]
                                                                      options:nil];
            album = collections.firstObject;
        }
        PHFetchResult<PHAsset *> *fetch = nil;
        @try {
            fetch = O2PhotosFetchAssets(album, media_type, favorites_only, start_ms, end_ms, YES);
        } @catch (NSException *exception) {
            fetch = nil;
        }
        if (fetch == nil) {
            return O2PhotosCopyString(O2PhotosJSONString(@{@"fallback": @YES}));
        }

        NSUInteger total = fetch.count;
        unsigned long long page_start = 0;
        unsigned long long page_count = 0;
        int page_truncated = 0;
        o2_photos_page_bounds(
            (unsigned long long)total,
            offset,
            limit,
            &page_start,
            &page_count,
            &page_truncated
        );
        NSMutableArray<NSDictionary *> *assets = [NSMutableArray arrayWithCapacity:page_count];
        for (unsigned long long index = 0; index < page_count; index++) {
            @autoreleasepool {
                PHAsset *asset = [fetch objectAtIndex:(NSUInteger)(page_start + index)];
                if (asset != nil) {
                    [assets addObject:O2PhotosCheapDictionary(asset)];
                }
            }
        }
        // In C, `x ? YES : NO` is an int, and @() of it goes as 0 or 1: Rust
        // refuses that as a boolean.
        BOOL truncated = page_truncated != 0;
        return O2PhotosCopyString(O2PhotosJSONString(@{
            @"assets": assets,
            @"total": @(total),
            @"truncated": @(truncated),
        }));
    }
}

/// The name, size, unedited name, kind and date of each asset in `ids_json` (a
/// JSON array of `localIdentifier`s), from its resources as `o2_photos_list_json`
/// reads them. Assets that no longer exist, or that an iPhone's limited
/// access leaves out, are left out.
char *o2_photos_details_json(const char *ids_json) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (ids_json == NULL) {
            return O2PhotosJSONError(@"Faltan los elementos de Fotos.");
        }
        NSData *data = [NSData dataWithBytes:ids_json length:strlen(ids_json)];
        id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![parsed isKindOfClass:[NSArray class]]) {
            return O2PhotosJSONError(@"Los elementos de Fotos pedidos no son una lista.");
        }
        NSMutableArray<NSString *> *ids = [NSMutableArray array];
        for (id value in (NSArray *)parsed) {
            if ([value isKindOfClass:[NSString class]] && [value length] > 0) {
                [ids addObject:value];
            }
        }
        NSMutableArray<NSDictionary *> *details = [NSMutableArray arrayWithCapacity:ids.count];
        if (ids.count > 0) {
            PHFetchOptions *options = [[PHFetchOptions alloc] init];
            options.includeHiddenAssets = YES;
            options.includeAllBurstAssets = YES;
            PHFetchResult<PHAsset *> *fetch =
                [PHAsset fetchAssetsWithLocalIdentifiers:ids options:options];
            NSUInteger count = fetch.count;
            for (NSUInteger index = 0; index < count; index++) {
                @autoreleasepool {
                    PHAsset *asset = [fetch objectAtIndex:index];
                    if (asset == nil) {
                        continue;
                    }
                    NSDictionary *full = O2PhotosAssetDictionary(asset);
                    long long modified = 0;
                    if (asset.modificationDate != nil) {
                        modified = (long long)llround(
                            asset.modificationDate.timeIntervalSince1970 * 1000.0
                        );
                    }
                    [details addObject:@{
                        @"id": full[@"id"],
                        @"modified": @(modified),
                        @"name": full[@"name"],
                        @"size": full[@"size"],
                        @"original_name": full[@"original_name"],
                        @"media_type": full[@"media_type"],
                        @"date": full[@"date"],
                    }];
                }
            }
        }
        return O2PhotosCopyString(O2PhotosJSONString(@{@"details": details}));
    }
}

char *o2_photos_asset_json(const char *identifier) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosJSONError(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (identifier == NULL) {
            return O2PhotosJSONError(@"Falta el identificador del elemento de Fotos.");
        }
        NSString *local_identifier = [NSString stringWithUTF8String:identifier];
        if (local_identifier.length == 0) {
            return O2PhotosJSONError(@"El identificador del elemento de Fotos está vacío.");
        }

        PHFetchResult<PHAsset *> *result =
            [PHAsset fetchAssetsWithLocalIdentifiers:@[local_identifier] options:nil];
        PHAsset *asset = result.firstObject;
        if (asset == nil) {
            return O2PhotosJSONError(@"Ese elemento ya no está en la biblioteca de Fotos.");
        }
        return O2PhotosCopyString(O2PhotosJSONString(O2PhotosAssetDictionary(asset)));
    }
}

#if TARGET_OS_IOS
/// What `o2_photos_export` returns when there was no connection to bring the
/// original from iCloud with (`NO_CONNECTION` in photos.rs): the iPhone waits
/// for one, where the Mac says it as any other error.
static NSString *const O2PhotosNoConnection = @"no-connection";

static BOOL O2PhotosIsConnectionError(NSError *error) {
    for (NSError *cause = error; cause != nil; cause = cause.userInfo[NSUnderlyingErrorKey]) {
        if ([cause.domain isEqualToString:NSURLErrorDomain] && cause.code != NSURLErrorCancelled) {
            return YES;
        }
        if ([cause.domain isEqualToString:PHPhotosErrorDomain] &&
            cause.code == PHPhotosErrorNetworkError) {
            return YES;
        }
    }
    return NO;
}
#endif

/// Export a file of an asset to `destination`: its original (`kind` 0) or one
/// of its secondary files (see `O2PhotosKindPairedVideo`). Returns NULL on
/// success, or a malloc'd error message. Blocking: call it from a worker.
char *o2_photos_export(
    const char *identifier,
    int kind,
    const char *destination,
    const char *request_key,
    void *context,
    O2PhotosProgressCallback progress
) {
    @autoreleasepool {
        if (!O2PhotosHasAccess()) {
            return O2PhotosCopyString(@"Cúmulo no tiene permiso para leer Fotos.");
        }
        if (identifier == NULL || destination == NULL) {
            return O2PhotosCopyString(@"Faltan datos para exportar el elemento de Fotos.");
        }
        if (@available(macOS 10.15, *)) {
            // PHAssetResourceManager and its request options exist here.
        } else {
            return O2PhotosCopyString(@"Subir desde Fotos requiere macOS 10.15 o posterior.");
        }

        NSString *local_identifier = [NSString stringWithUTF8String:identifier];
        NSString *path = [NSString stringWithUTF8String:destination];
        NSString *active_key =
            request_key != NULL ? [NSString stringWithUTF8String:request_key] : nil;
        if (local_identifier.length == 0 || path.length == 0) {
            return O2PhotosCopyString(@"Faltan datos para exportar el elemento de Fotos.");
        }

        PHFetchResult<PHAsset *> *result =
            [PHAsset fetchAssetsWithLocalIdentifiers:@[local_identifier] options:nil];
        PHAsset *asset = result.firstObject;
        if (asset == nil) {
            return O2PhotosCopyString(@"Ese elemento ya no está en la biblioteca de Fotos.");
        }

        PHAssetResource *resource = O2PhotosResourceOfKind(asset, kind);
        if (resource == nil) {
            return O2PhotosCopyString(@"Este elemento no tiene un archivo que se pueda descargar.");
        }

        NSFileManager *file_manager = [NSFileManager defaultManager];
        NSString *parent = [path stringByDeletingLastPathComponent];
        [file_manager createDirectoryAtPath:parent
               withIntermediateDirectories:YES
                                attributes:nil
                                     error:nil];
        [file_manager removeItemAtPath:path error:nil];
        if (![file_manager createFileAtPath:path contents:nil attributes:nil]) {
            return O2PhotosCopyString(@"No se ha podido crear el archivo temporal.");
        }

        NSFileHandle *handle = [NSFileHandle fileHandleForWritingAtPath:path];
        if (handle == nil) {
            [file_manager removeItemAtPath:path error:nil];
            return O2PhotosCopyString(@"No se ha podido abrir el archivo temporal.");
        }

        __block NSError *export_error = nil;
        __block unsigned long long written = 0;
        O2PhotosRequest *request = [[O2PhotosRequest alloc] init];
        if (active_key.length > 0) {
            NSMutableDictionary *requests = O2PhotosRequests();
            @synchronized (requests) {
                requests[active_key] = request;
            }
        }
        unsigned long long known_total = O2PhotosResourceSize(resource);
        dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);

        PHAssetResourceRequestOptions *options = [[PHAssetResourceRequestOptions alloc] init];
        options.networkAccessAllowed = YES;

        PHAssetResourceDataRequestID request_id =
            [[PHAssetResourceManager defaultManager]
                requestDataForAssetResource:resource
                                    options:options
                      dataReceivedHandler:^(NSData *data) {
            @synchronized (handle) {
                if (export_error != nil) {
                    return;
                }
                @try {
                    [handle writeData:data];
                    written += data.length;
                } @catch (NSException *exception) {
                    export_error = [NSError
                        errorWithDomain:@"O2CloudPhotos"
                                   code:1
                               userInfo:@{
                                   NSLocalizedDescriptionKey:
                                       exception.reason ?: @"No se ha podido escribir el archivo",
                               }];
                    // A full disk or the like: nothing more is wanted, so
                    // PhotoKit stops downloading the rest from iCloud.
                    O2PhotosCancelRequest(request);
                }
            }
            if (progress != NULL) {
                progress(context, written, known_total);
            }
        }
              completionHandler:^(NSError *error) {
            @synchronized (handle) {
                if (error != nil && export_error == nil) {
                    export_error = error;
                }
            }
            @synchronized (request) {
                request.finished = YES;
            }
            if (active_key.length > 0) {
                NSMutableDictionary *requests = O2PhotosRequests();
                @synchronized (requests) {
                    if (requests[active_key] == request) {
                        [requests removeObjectForKey:active_key];
                    }
                }
            }
            dispatch_semaphore_signal(semaphore);
        }];

        // It may already have been cancelled (or ended) while starting.
        @synchronized (request) {
            request.identifier = request_id;
            request.started = YES;
            if (request.cancelled && !request.finished) {
                [[PHAssetResourceManager defaultManager] cancelDataRequest:request_id];
            }
        }

        dispatch_semaphore_wait(semaphore, DISPATCH_TIME_FOREVER);

        @synchronized (handle) {
            @try {
                [handle closeFile];
            } @catch (NSException *exception) {
                // Nothing useful to do: the file is removed below if needed.
            }
        }

        if (export_error != nil) {
            [file_manager removeItemAtPath:path error:nil];
#if TARGET_OS_IOS
            if (O2PhotosIsConnectionError(export_error)) {
                return O2PhotosCopyString(O2PhotosNoConnection);
            }
#endif
            return O2PhotosCopyString(
                export_error.localizedDescription ?: @"No se ha podido exportar el elemento de Fotos."
            );
        }
        if (written == 0) {
            [file_manager removeItemAtPath:path error:nil];
            return O2PhotosCopyString(@"Fotos no ha devuelto ningún dato para este elemento.");
        }
#if TARGET_OS_IOS
        // The CLI sends a file's date as O2's: when it was taken, not when it
        // was exported. And always the same one, however many times it is: a
        // large video whose upload was cut goes on from its parts only if
        // they are of the same date.
        if (asset.creationDate != nil) {
            [file_manager setAttributes:@{NSFileModificationDate : asset.creationDate}
                           ofItemAtPath:path
                                  error:nil];
        }
#endif
        return NULL;
    }
}

int o2_photos_cancel_export(const char *request_key) {
    if (request_key == NULL) {
        return 0;
    }
    NSString *key = [NSString stringWithUTF8String:request_key];
    NSMutableDictionary *requests = O2PhotosRequests();
    O2PhotosRequest *request = nil;
    @synchronized (requests) {
        request = requests[key];
    }
    if (request == nil) {
        return 0;
    }
    return O2PhotosCancelRequest(request) ? 1 : 0;
}

void o2_photos_free(char *value) {
    if (value != NULL) {
        free(value);
    }
}
