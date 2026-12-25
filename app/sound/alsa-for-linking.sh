#!/bin/sh
# Makes a stand-in for ALSA's library, so that a Mac can link programs for Linux. It has the names of all functions, with
# their versions, and does nothing. On Linux the real library is there: every desktop has libasound.so.2.
#
#   sh sound/alsa-for-linking.sh FOLDER x86_64-linux-gnu      (or aarch64-linux-gnu)
#   PKG_CONFIG=FOLDER/pkg-config PKG_CONFIG_ALLOW_CROSS=1 cargo zigbuild --release --target x86_64-unknown-linux-gnu
set -eu
folder=$1 target=$2
mkdir -p "$folder"
folder=$(cd "$folder" && pwd)
names=$(cat "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/alsa-sys-*/src/generated.rs | sed -n 's/^ *pub fn \([a-z_0-9]*\).*/\1/p' | sort -u)
for name in $names; do echo "void $name(void) {}"; done > "$folder/asound.c"
# Each function with its version. Without them Linux gives the program the functions of 2002, which have the same names and
# answer in another way: every microphone then has 0 channels.
for name in $names; do
  version=$(awk -v name="$name" '$1 == name { print $2 }' "$(dirname "$0")/alsa-versions.txt")
  echo "${version:-ALSA_0.9} $name"
done | sort -V | awk '
  $1 != last { if (last) print "}" before ";"; before = last ? " " last : ""; print $1 " {"; last = $1 }
  { print "  " $2 ";" }
  END { print "}" before ";" }' > "$folder/asound.map"
zig cc -target "$target" -shared -fPIC -Wl,-soname,libasound.so.2 -Wl,--version-script="$folder/asound.map" \
  -o "$folder/libasound.so" "$folder/asound.c"
escaped=$(printf %s "$folder" | sed 's/ /\\ /g')
cat > "$folder/pkg-config" <<END
#!/bin/sh
case "\$*" in
*--modversion*) echo 1.2.0 ;;
*alsa*) echo '-L$escaped -lasound' ;;
*) exit 1 ;;
esac
END
chmod +x "$folder/pkg-config"
