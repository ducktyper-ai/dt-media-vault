# Host layout directories under ZEO_ROOT. Source this file; do not execute it.

zeo_fail() {
    printf 'ZEO_ROOT: %s\n' "$1" >&2
    exit 2
}

# Print $ZEO_ROOT/$1, creating it one level at a time. A symlink at any level is
# refused before anything is created beyond it.
zeo_dir() {
    local path=$ZEO_ROOT part
    local IFS=/
    for part in $1; do
        path="$path/$part"
        [[ ! -L $path ]] || zeo_fail "$path is a symlink"
        [[ -d $path ]] || mkdir -p -- "$path" || zeo_fail "cannot create $path"
        [[ -w $path ]] || zeo_fail "$path is not writable"
    done
    printf '%s\n' "$path"
}

[[ -n ${ZEO_ROOT:-} ]] || zeo_fail 'set it to the host root directory'
[[ $ZEO_ROOT == /?* ]] || zeo_fail 'must be an absolute directory below /'
[[ -d $ZEO_ROOT && -w $ZEO_ROOT ]] || zeo_fail 'must be an existing writable directory'
[[ $(cd -P -- "$ZEO_ROOT" && pwd -P) == "$ZEO_ROOT" ]] ||
    zeo_fail 'must be a canonical path without symlinks or a trailing slash'
