set -e
cd vids; W=$PWD; export FF_STATIC=1 FF_MORE="bcrypt user32 ole32 advapi32" FF_INCLUDE="$(cygpath -m $W/ff/include)" FF_LIB="$(cygpath -m $W/ff/lib)"
cd proto; CARGO_TARGET_DIR=../tff cargo build --release 2>&1 | grep -v "Compiling\|Download" | tail -25; cd ..; ls -l tff/release/vproto.exe
curl -sSLo b.zip https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-win64-gpl-9.1.zip; 7z x -y b.zip > /dev/null; mv ffmpeg*gpl* gen
G="gen/bin/ffmpeg -v error -y"; A="-f lavfi -i sine=frequency=440:sample_rate=48000"
$G -f lavfi -i "testsrc2=size=1920x1080:rate=30,noise=alls=12:allf=t" $A -t 12 -c:v libx264 -preset ultrafast -b:v 8M -g 60 -pix_fmt yuv420p -c:a aac files/h264-1080p30.mp4
$G -f lavfi -i "testsrc2=size=3840x2160:rate=60" -t 6 -c:v libx264 -preset ultrafast -b:v 30M -g 60 -pix_fmt yuv420p files/h264-2160p60.mp4
one() { timeout 90 "$@" 2>&1 | cut -c1-330 || echo "FAILED $?: $*"; }
echo "--- FFmpeg linked in, every measure on"
one tff/release/vproto.exe play ff files/h264-1080p30.mp4 1920 1080 4 for=4 v
one tff/release/vproto.exe play ff files/h264-2160p60.mp4 1920 1080 4 for=4
