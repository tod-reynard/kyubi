# SPDX-FileCopyrightText: 2027 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later

# Takes pictures of the desktop with Kyubi in each native look. Not for master.
set -uo pipefail
ctl="target/debug/kyubi-ctl.exe --fixture empty"
mkdir -p out
$ctl launch --window shown | tee out/launch.json
root=$(python -c "import json;d=json.load(open('out/launch.json'));print(d.get('data_root') or d.get('root') or d.get('result',{}).get('data_root'))" | tr -d '\r')
echo "$root" | sed 's/.*[\\/]//' > out/root-name.txt
conf=$(cygpath -u "$root")/config
shot() {
  sleep 2
  powershell -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \$b=[System.Windows.Forms.SystemInformation]::VirtualScreen; \$p=New-Object System.Drawing.Bitmap \$b.Width,\$b.Height; \$g=[System.Drawing.Graphics]::FromImage(\$p); \$g.CopyFromScreen(\$b.Location,[System.Drawing.Point]::Empty,\$b.Size); \$p.Save('out/$1.png')"
}
ls -R "$conf" > out/conf.txt 2>&1
settings() {
  mkdir -p "$conf"
  printf '[privacy.screen_capture]\nexclude = false\n\n[labs]\nnative_menus = %s\n\n[appearance]\ntheme = "%s"\nmode = "%s"\n' "$3" "$1" "$2" > "$conf/settings.toml"
  sleep 2
}
powershell -NoProfile -Command "Get-CimInstance Win32_OperatingSystem | Select-Object Caption,BuildNumber | Format-List" > out/os.txt
settings fluent light true
$ctl do theme_editor::Open > out/do.json 2>&1
shot fluent-light
for mode in light dark; do
  settings fluent $mode true
  $ctl do context_menu::Open >> out/do.json 2>&1
  shot menu-own-$mode
  $ctl keys escape >> out/do.json 2>&1
done
shot after-escape
settings fluent dark false
$ctl do context_menu::Open >> out/do.json 2>&1
shot menu-within-dark
$ctl keys escape >> out/do.json 2>&1
for theme in macos adwaita breeze system; do settings $theme light true; shot $theme-light; done
$ctl logs > out/logs.json 2>&1
$ctl shutdown || true
