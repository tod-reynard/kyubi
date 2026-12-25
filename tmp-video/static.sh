# FFmpeg as it would be shipped: built here from source, linked into the program.
set -e
W=$PWD/vids; mkdir -p $W/files; cd $W; cp -r ../tmp-video/vidw/. .; cp -r ../crates/kyubi-platform platform; cp ../Cargo.toml root.toml
python fix.py; which cl link nasm make
curl -sSLO https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz; tar xf ffmpeg-9.1.tar.xz; mkdir b; cd b
time ../ffmpeg-9.1/configure --toolchain=msvc --prefix=$W/ff --extra-cflags=-MD --disable-programs --disable-doc --disable-network --disable-autodetect --disable-avdevice --disable-avfilter --disable-encoders --disable-muxers --disable-hwaccels --disable-protocols --disable-debug --enable-static --disable-shared > ../conf.log 2>&1 || { tail -30 ../conf.log ffbuild/config.log; exit 1; }
time make -j4 > ../make.log 2>&1 || { tail -30 ../make.log; exit 1; }
make install > /dev/null 2>&1; cd ..; ls -l ff/lib; for l in ff/lib/lib*.a; do n=$(basename $l .a); cp $l ff/lib/${n#lib}.lib; done
cat b/ffbuild/config.mak | grep -i "^EXTRALIBS"
