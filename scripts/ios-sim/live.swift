// Une una foto y un vídeo en una Live Photo, como los deja la cámara del
// iPhone: el mismo identificador en los dos y, en el vídeo, una pista que
// dice cuál de sus momentos es la foto. Sin ella, Fotos los toma por dos cosas.
//
//   swift live.swift foto.jpg video.mov salida.JPG salida.MOV

import AVFoundation
import ImageIO

let paths = CommandLine.arguments.dropFirst().map { URL(fileURLWithPath: $0) }
let (photo, video, photoOut, videoOut) = (paths[0], paths[1], paths[2], paths[3])
let id = UUID().uuidString

let source = CGImageSourceCreateWithURL(photo as CFURL, nil)!
let image = CGImageDestinationCreateWithURL(photoOut as CFURL, CGImageSourceGetType(source)!, 1, nil)!
CGImageDestinationAddImageFromSource(image, source, 0, [kCGImagePropertyMakerAppleDictionary: ["17": id]] as CFDictionary)
guard CGImageDestinationFinalize(image) else { fatalError("no se ha podido escribir la foto") }

func item(_ key: String, _ value: NSCopying & NSObjectProtocol, _ type: CFString) -> AVMutableMetadataItem {
  let item = AVMutableMetadataItem()
  item.keySpace = .quickTimeMetadata
  item.key = key as NSString
  item.value = value
  item.dataType = type as String
  return item
}

let asset = AVURLAsset(url: video)
let track = try await asset.loadTracks(withMediaType: .video)[0]
let reader = try AVAssetReader(asset: asset)
let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
reader.add(output)

try? FileManager.default.removeItem(at: videoOut)
let writer = try AVAssetWriter(outputURL: videoOut, fileType: .mov)
writer.metadata = [item("com.apple.quicktime.content.identifier", id as NSString, kCMMetadataBaseDataType_UTF8)]
let frames = AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: try await track.load(.formatDescriptions)[0])
let still = "com.apple.quicktime.still-image-time"
var format: CMFormatDescription?
CMMetadataFormatDescriptionCreateWithMetadataSpecifications(
  allocator: nil, metadataType: kCMMetadataFormatType_Boxed,
  metadataSpecifications: [
    [
      kCMMetadataFormatDescriptionMetadataSpecificationKey_Identifier: "mdta/\(still)",
      kCMMetadataFormatDescriptionMetadataSpecificationKey_DataType: kCMMetadataBaseDataType_SInt8,
    ]
  ] as CFArray, formatDescriptionOut: &format)
let moments = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: format)
let adaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: moments)
writer.add(frames)
writer.add(moments)
writer.startWriting()
reader.startReading()
writer.startSession(atSourceTime: .zero)
adaptor.append(
  AVTimedMetadataGroup(
    items: [item(still, 0 as NSNumber, kCMMetadataBaseDataType_SInt8)],
    timeRange: CMTimeRange(start: CMTime(value: 1, timescale: 1), duration: CMTime(value: 1, timescale: 30))))
moments.markAsFinished()
while let sample = output.copyNextSampleBuffer() {
  while !frames.isReadyForMoreMediaData { usleep(1000) }
  frames.append(sample)
}
frames.markAsFinished()
await writer.finishWriting()
guard writer.status == .completed else { fatalError("no se ha podido escribir el vídeo: \(writer.error!)") }
