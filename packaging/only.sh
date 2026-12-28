# Sourced by scripts/dmg.sh and packaging/gather.sh. They copy whole folders, and beside some of the models lies what Eyeline keeps
# about whoever builds it. So a package is only made when everything in it is known.

# The names of the voices, as in scripts/voice.sh.
VOICES='voices/(easton|miles|trevor|micah|russell|harper|hadley|marlowe|zoey|everly)\.safetensors'

# only FOLDER KNOWN: stops when anything else is in it, also a link or an empty folder. What the Finder leaves behind is taken out.
only() {
  local all strange
  find "$1" -name .DS_Store -delete
  all=$(cd "$1" && find . -type f -print -o -type d -empty -print -o ! -type d -exec printf '%s (a link)\n' {} \;)
  strange=$(LC_ALL=C grep -vxE "\./($2)" <<< "$all") || [ $? = 1 ]
  [ -z "$strange" ] || { printf 'These do not belong into a package. Take them out of where they come from:\n%s\n' "$strange" >&2; exit 1; }
}
