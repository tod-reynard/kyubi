#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Writes kyubi-media's attachment corpus (verification.md §17, the corpus
# test; crates/kyubi-media/tests/corpus.rs) into the directory it is given.
#
# Every file is written by a real tool, not by kyubi's code or its tests:
# ffmpeg encodes the pictures, sound and video from its own test sources, and
# ExifTool, Python's zipfile and the shell add the metadata a camera, phone,
# editor or archiver leaves. The metadata is made up: the strings below, a
# place in the open sea and a date in 2001. Nothing comes from this machine,
# and every time written into a file is given here explicitly, so no local
# time or time zone reaches it. corpus.rs lists, for each file, what this
# script put into it.
#
# Usage: scripts/media-corpus.sh crates/kyubi-media/tests/corpus
# Needs ffmpeg (with libwebp, libx264, libvpx, libmp3lame and libvorbis),
# exiftool and python on PATH. Check each file with `exiftool -a -G1 <file>`
# before committing it.

set -euo pipefail

out=${1:?the output directory}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

ff() { ffmpeg -hide_banner -loglevel error -y "$@"; }
et() { exiftool -q -q -overwrite_original "$@"; }

# The made-up metadata, also listed in corpus.rs.
MAKE=CorpusCam
MODEL="CorpusCam Model 7"
SERIAL=SERIAL-CORPUS-0001
PERSON="Corpus Person"
SOFTWARE="CorpusSoft 1.0"
WHEN="2001:02:03 04:05:06"
OFFSET="+09:30"
LAT=12.3456
LON=65.4321
TITLE="Corpus title"
COMMENT="Corpus comment"

picture="testsrc2=size=64x48:rate=1"
moving="testsrc2=size=64x48:rate=4"
tone="sine=frequency=440:sample_rate=22050"

# A camera photo: EXIF with a place, the device, its owner, the time with
# its offset, the software, an orientation and a thumbnail; XMP naming a
# creator; a comment.
ff -f lavfi -i "$picture" -frames:v 1 -c:v mjpeg "$work/photo.jpg"
ff -f lavfi -i "testsrc2=size=16x12:rate=1" -frames:v 1 -c:v mjpeg "$work/thumb.jpg"
cp "$work/photo.jpg" "$out/photo-camera.jpg"
et -EXIF:Make="$MAKE" -EXIF:Model="$MODEL" -EXIF:SerialNumber="$SERIAL" \
  -EXIF:Artist="$PERSON" -EXIF:Software="$SOFTWARE" \
  -EXIF:DateTimeOriginal="$WHEN" -EXIF:OffsetTimeOriginal="$OFFSET" \
  -EXIF:GPSLatitude="$LAT" -EXIF:GPSLatitudeRef=N \
  -EXIF:GPSLongitude="$LON" -EXIF:GPSLongitudeRef=E \
  -EXIF:Orientation#=6 "-ThumbnailImage<=$work/thumb.jpg" \
  -XMP-dc:Creator="$PERSON" -File:Comment="$COMMENT" \
  "$out/photo-camera.jpg"

# A phone's motion photo: a photo with EXIF, and its video after the JPEG's
# end-of-image marker.
ff -f lavfi -i "$moving" -t 1 -c:v libx264 -pix_fmt yuv420p "$work/motion.mp4"
cp "$work/photo.jpg" "$work/motion.jpg"
et -EXIF:Make="$MAKE" -EXIF:Model="$MODEL" -EXIF:DateTimeOriginal="$WHEN" \
  "$work/motion.jpg"
cat "$work/motion.jpg" "$work/motion.mp4" > "$out/photo-motion.jpg"

# A JPEG as ffmpeg's encoder writes it, with its JFIF segment and the
# encoder's comment, and nothing else.
cp "$work/photo.jpg" "$out/photo-encoder.jpg"

# A screenshot: PNG text chunks naming the author, the software and the
# time; an EXIF chunk with the device and an orientation; XMP.
ff -f lavfi -i "$picture" -frames:v 1 -c:v png "$out/screenshot.png"
et -PNG:Author="$PERSON" -PNG:Software="$SOFTWARE" -PNG:Comment="$COMMENT" \
  -PNG:CreationTime="$WHEN" -EXIF:Make="$MAKE" -EXIF:Orientation#=3 \
  -XMP-dc:Title="$TITLE" "$out/screenshot.png"

# A PNG as ffmpeg's encoder writes it.
ff -f lavfi -i "$picture" -frames:v 1 -c:v png "$out/plain.png"

# WebP, still and animated, with EXIF and XMP.
ff -f lavfi -i "$picture" -frames:v 1 -c:v libwebp "$out/still.webp"
et -EXIF:Make="$MAKE" -EXIF:Artist="$PERSON" -EXIF:DateTimeOriginal="$WHEN" \
  -XMP-dc:Creator="$PERSON" "$out/still.webp"
ff -f lavfi -i "$moving" -t 1 -c:v libwebp_anim -loop 0 "$out/animated.webp"
et -EXIF:Make="$MAKE" -XMP-dc:Creator="$PERSON" "$out/animated.webp"

# An animated GIF with its loop extension and a comment.
ff -f lavfi -i "$moving" -t 1 -loop 0 "$out/animated.gif"
et -File:Comment="$COMMENT" "$out/animated.gif"

# Video: MP4 and QuickTime with a place, the device, the software and a
# creation time; WebM with a title.
ff -f lavfi -i "$moving" -t 1 -c:v libx264 -pix_fmt yuv420p \
  -metadata creation_time="2001-02-03T04:05:06Z" "$work/clip.mp4"
cp "$work/clip.mp4" "$out/clip.mp4"
et -Keys:GPSCoordinates="$LAT, $LON, 0" -Keys:Make="$MAKE" \
  -Keys:Model="$MODEL" -Keys:Software="$SOFTWARE" \
  -Keys:CreationDate="$WHEN$OFFSET" "$out/clip.mp4"
ff -f lavfi -i "$moving" -t 1 -c:v libx264 -pix_fmt yuv420p -f mov \
  -metadata creation_time="2001-02-03T04:05:06Z" "$out/clip.mov"
et -Keys:GPSCoordinates="$LAT, $LON, 0" -Keys:Make="$MAKE" \
  -Keys:Model="$MODEL" "$out/clip.mov"
ff -f lavfi -i "$moving" -t 1 -c:v libvpx -b:v 50k \
  -metadata title="$TITLE" "$out/clip.webm"

# Audio with tags naming the artist, the year, the encoder and a comment.
tags=(-metadata artist="$PERSON" -metadata date=2001
  -metadata title="$TITLE" -metadata comment="$COMMENT"
  -metadata encoded_by="$SOFTWARE")
ff -f lavfi -i "$tone" -t 0.5 -c:a libmp3lame "${tags[@]}" "$out/song.mp3"
ff -f lavfi -i "$tone" -t 0.5 -c:a flac "${tags[@]}" "$out/song.flac"
ff -f lavfi -i "$tone" -t 0.5 -c:a libvorbis "${tags[@]}" "$out/song.ogg"
ff -f lavfi -i "$tone" -t 0.5 -c:a aac -f ipod "${tags[@]}" "$out/song.m4a"
ff -f lavfi -i "$tone" -t 0.5 -c:a pcm_s16le "${tags[@]}" "$out/sound.wav"

# A one-page PDF, then an editor's incremental update adding Info entries
# for the author, the software and the times, and XMP.
python "$(dirname "$0")/media-corpus.py" pdf "$out/document.pdf" < /dev/null
et -PDF:Author="$PERSON" -PDF:Creator="$SOFTWARE" -PDF:Producer="$SOFTWARE" \
  -PDF:CreateDate="$WHEN$OFFSET" -PDF:ModifyDate="$WHEN$OFFSET" \
  -XMP-dc:Creator="$PERSON" -XMP-xmp:MetadataDate="$WHEN$OFFSET" \
  -XMP-xmp:ModifyDate="$WHEN$OFFSET" -XMP-xmp:CreateDate="$WHEN$OFFSET" \
  "$out/document.pdf"

# A ZIP archive whose entry carries an MS-DOS time, a UTC time in an
# extended-timestamp extra field, and a comment.
python "$(dirname "$0")/media-corpus.py" zip "$out/archive.zip" < /dev/null

# Plain text, and a TIFF, which has no allow-list entry.
printf 'A note with no metadata.\n' > "$out/notes.txt"
ff -f lavfi -i "$picture" -frames:v 1 -c:v tiff "$out/scan.tiff"
et -EXIF:Make="$MAKE" "$out/scan.tiff"
