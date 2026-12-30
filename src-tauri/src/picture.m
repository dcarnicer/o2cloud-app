// A picture made small (song_pictures.rs): ImageIO reads any format the
// system knows and decodes no more of it than the size asked for.

#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>

#include <stdlib.h>
#include <string.h>

/// The picture in `bytes`, turned as its EXIF says and of at most `side`
/// pixels each way, as a JPEG malloc'd for the caller to free; NULL if it
/// isn't a picture.
unsigned char *cumulo_small_picture(const unsigned char *bytes, size_t length, int side, size_t *out_length) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
        if (source == NULL) {
            return NULL;
        }
        NSDictionary *options = @{
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform : @YES,
            (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize : @(side),
        };
        CGImageRef image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
        CFRelease(source);
        if (image == NULL) {
            return NULL;
        }
        NSMutableData *jpeg = [NSMutableData data];
        CGImageDestinationRef destination =
            CGImageDestinationCreateWithData((__bridge CFMutableDataRef)jpeg, CFSTR("public.jpeg"), 1, NULL);
        BOOL written = NO;
        if (destination != NULL) {
            NSDictionary *quality = @{(__bridge NSString *)kCGImageDestinationLossyCompressionQuality : @0.8};
            CGImageDestinationAddImage(destination, image, (__bridge CFDictionaryRef)quality);
            written = CGImageDestinationFinalize(destination);
            CFRelease(destination);
        }
        CGImageRelease(image);
        unsigned char *out = written && jpeg.length > 0 ? malloc(jpeg.length) : NULL;
        if (out != NULL) {
            memcpy(out, jpeg.bytes, jpeg.length);
            *out_length = jpeg.length;
        }
        return out;
    }
}
