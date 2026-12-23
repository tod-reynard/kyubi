# run at the repository root; needs e2e-up done and the app built
set -u
export LC_ALL=C.UTF-8 LANG=C.UTF-8
exe=; [ "${RUNNER_OS:-}" = Windows ] && exe=.exe
ctl() { target/debug/kyubi-ctl$exe --fixture default --instance look2 "$@"; }
[ -n "${SKIP:-}" ] || { ctl launch --window shown --timeout 120 | tail -c 600; ctl fixture login kyubi-a --timeout 90s | tail -c 300; }
act() { ctl do "$@" 2>&1 | grep -a error | cut -c1-200; }
act workspace::OpenNavigator
act navigator::BrowseAccount '{"account":1}'
act navigator::ShowTab '{"tab":"outside"}'
ctl wait text general --timeout 30s >/dev/null
act navigator::SelectNext
act navigator::OpenTab
sleep 2
FLAGS=$'\U1f1ef\U1f1f5\U1f1e9\U1f1ea\U1f1eb\U1f1f7'
ctl peer peer-a send general "Flags $FLAGS and faces "$'\U1f600\U1f602\u2764\ufe0f\U1f44d\U1f389' >/dev/null
mkdir -p out
for style in system blobmoji noto openmoji twemoji; do
  act workspace::OpenSettings
  ctl do settings_editor::Set "{\"key\":\"appearance.emoji\",\"value\":\"$style\"}" | cut -c1-200
  sleep 1
  [ $style = noto ] && ctl screenshot out/settings.png >/dev/null
  act tab_group::Close
  act timeline::FocusComposer
  ctl keys "ctrl-a" >/dev/null; ctl keys "backspace" >/dev/null
  ctl type -- "a $FLAGS b "$'\u2764\ufe0f'" end" >/dev/null
  ctl keys "shift-left shift-left shift-left shift-left shift-left shift-left shift-left" >/dev/null
  sleep 1
  ctl screenshot out/$style.png >/dev/null || import -window root out/$style.png
done
act palette::Open; ctl type -- "x $FLAGS" >/dev/null; sleep 1
ctl screenshot out/palette.png >/dev/null || import -window root out/palette.png
