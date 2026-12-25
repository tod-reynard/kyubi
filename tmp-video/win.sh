set -e
W=$PWD/vidw; mkdir -p $W/files; cd $W; cp -r ../crates/kyubi-platform platform; cp ../Cargo.toml root.toml
python fix.py
R=https://github.com/BtbN/FFmpeg-Builds/releases/download/latest
curl -sSLo a.zip $R/ffmpeg-n9.1-latest-win64-lgpl-shared-9.1.zip & curl -sSLo b.zip $R/ffmpeg-n9.1-latest-win64-gpl-9.1.zip & wait
7z x -y a.zip >/dev/null; 7z x -y b.zip >/dev/null; mv ffmpeg*lgpl* ff; mv ffmpeg*gpl* gen
gh release list -R zhongfly/mpv-winbuild -L 2; gh release view -R zhongfly/mpv-winbuild --json assets -q '.assets[].name' | grep -i dev || true
gh release download -R zhongfly/mpv-winbuild -p 'mpv-dev-lgpl-x86_64-2*' -D m; mkdir mpv; (cd mpv; 7z x -y ../m/$(ls ../m | head -1) >/dev/null); find mpv | head -20
LIBX=$(ls -d /c/Program\ Files*/Microsoft\ Visual\ Studio/*/*/VC/Tools/MSVC/*/bin/Hostx64/x64/lib.exe | tail -1); DUMP=${LIBX%lib.exe}dumpbin.exe
(echo "LIBRARY libmpv-2.dll"; echo EXPORTS; grep -oh "\bmpv_[a-z_]*(" proto/c/mpvplay.c | tr -d '(' | sort -u | grep -v "prepare\|mpv_play") > mpv.def
MSYS_NO_PATHCONV=1 "$LIBX" /def:mpv.def /machine:x64 /out:mpv.lib | tail -1
export FF_INCLUDE="$(cygpath -m $W/ff/include)" FF_LIB="$(cygpath -m $W/ff/lib)" MPV_LIB="$(cygpath -m $W)" MPV_INCLUDE="$(cygpath -m $(dirname $(dirname $(find $W/mpv -name client.h))))"
cd proto; CARGO_TARGET_DIR=../tff cargo build --release 2>&1 | grep -v "Compiling\|Download" | tail -5; CARGO_TARGET_DIR=../tmpv cargo build --release --features mpv 2>&1 | grep -v "Compiling\|Download" | tail -5; cd ..
cp ff/bin/*.dll tff/release/; cp ff/bin/*.dll $(find mpv -name "libmpv-2.dll") tmpv/release/
ls -l ff/bin/*.dll tmpv/release/libmpv-2.dll | awk '{print $5,$9}'
for d in ff/bin/avutil*.dll ff/bin/avcodec*.dll ff/bin/avformat*.dll ff/bin/sw*.dll tmpv/release/libmpv-2.dll; do echo "== $d"; MSYS_NO_PATHCONV=1 "$DUMP" /dependents $(cygpath -w $d) | grep -i "\.dll" | tail -n +2 | tr -d ' \r' | tr '\n' ' '; echo; done
G="gen/bin/ffmpeg -v error -y"; A="-f lavfi -i sine=frequency=440:sample_rate=48000"
$G -f lavfi -i "testsrc2=size=1920x1080:rate=30,noise=alls=12:allf=t" $A -t 30 -c:v libx264 -preset ultrafast -b:v 8M -g 60 -pix_fmt yuv420p -c:a aac -movflags +faststart files/h264-1080p30.mp4
$G -f lavfi -i "testsrc2=size=1920x1080:rate=60,noise=alls=10:allf=t" $A -t 12 -c:v libx264 -preset ultrafast -b:v 12M -g 120 -pix_fmt yuv420p -c:a aac files/h264-1080p60.mp4
$G -f lavfi -i "testsrc2=size=3840x2160:rate=60" -t 6 -c:v libx264 -preset ultrafast -b:v 30M -g 60 -pix_fmt yuv420p files/h264-2160p60.mp4
S="-f lavfi -i testsrc2=size=640x480:rate=25,noise=alls=8:allf=t -f lavfi -i sine=frequency=440:sample_rate=44100 -t 8"
$G $S -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 2M -c:a libopus files/vp9.webm; $G $S -c:v libsvtav1 -preset 12 -b:v 2M -c:a libopus files/av1.mkv 2>/dev/null; $G $S -c:v libx265 -preset ultrafast -x265-params log-level=none -pix_fmt yuv420p10le -c:a aac files/hevc10.mov
$G $S -c:v mpeg4 -vtag XVID -b:v 2M -c:a libmp3lame files/xvid.avi; $G $S -c:v wmv2 -b:v 2M -c:a wmav2 files/wmv.wmv; $G $S -c:v mpeg2video -b:v 3M -c:a mp2 files/mpeg2.ts; $G $S -c:v flv -b:v 2M -c:a libmp3lame files/old.flv
python hurt.py
one() { timeout 90 "$@" 2>&1 | cut -c1-330 || echo "FAILED $?: $*"; }
FF=tff/release/vproto.exe; MP=tmpv/release/vproto.exe; H=files/h264-1080p30.mp4
echo "--- which measure stops libmpv"; NEED=1111111111111111
for m in 0000101010000000 0000110010000000 0000100110000000 0000100011000000 0000100010100000 0000100010000001 0001100010000000 0010100010000000 0100100010000000 1000100010000000 0000110110000000 0000110010000001; do
  r=$(VP_OFF=$m one $MP play mpv $H 1280 720 4 for=1 | grep "^mpv" | cut -c1-60); echo "$m $r"
  case "$r" in *" ok "*) NEED=$m; break ;; esac
done
export VP_OFF=$NEED; echo "--- libmpv with these off: $NEED"
one $MP play mpv $H 1920 1080 4 for=3 v
x="$MP play mpv"; for f in h264-1080p30 h264-1080p60 h264-2160p60; do one $x files/$f.mp4 1920 1080 4 for=5; done; one $x files/h264-2160p60.mp4 3840 2160 4 for=5; one $x $H 1920 1080 4 seek=20,5,27.5 lat=100; for f in vp9.webm av1.mkv hevc10.mov xvid.avi wmv.wmv mpeg2.ts old.flv bad-half.mp4 bad-bits.mp4 bad-bits.avi bad-bits.ts bad-noise.mp4 bad-empty.mp4; do one $x files/$f 1280 720 2 for=2; done
