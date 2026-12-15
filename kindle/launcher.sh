#!/bin/sh
# Name: Folio 2
# Author: Folio
# Icon: @ICON@
# DontUseFBInk
[ -n "$FOLIO_ROOT" ] || FOLIO_ROOT=/mnt/us/folio
export FOLIO_ROOT
[ -d "$FOLIO_ROOT" ] || mkdir -p "$FOLIO_ROOT" || exit 1
dir=$FOLIO_ROOT/native-v2
[ ! -d /tmp/folio-v2-session ] || exit 2
mkdir -p "$dir" "$FOLIO_ROOT/import" "$FOLIO_ROOT/notes" || exit 1
if [ ! -s "$dir/folio" ] || [ ! -s "$dir/session.sh" ] || [ "$(cat "$dir/version" 2>/dev/null)" != "@VERSION@" ];then
    start=$(awk '/^__FOLIO_FILES__$/{print NR+1;exit}' "$0")
    [ -n "$start" ] || exit 1
    if command -v sha256sum >/dev/null 2>&1;then
        sum=$(tail -n +"$start" "$0" | sha256sum | awk '{print $1}')
        [ "$sum" = "@VERSION@" ] || exit 1
    fi
    stage=$dir/upgrade-$$
    mkdir "$stage" || exit 1
    tail -n +"$start" "$0" | tar -xf - -C "$stage" || exit 1
    for file in session.sh folio;do
        [ -s "$stage/$file" ] && mv -f "$stage/$file" "$dir/" || exit 1
    done
    rmdir "$stage"
    echo '@VERSION@' >"$dir/version"
fi
chmod +x "$dir/folio" 2>/dev/null
[ "$1" != '--unpack-only' ] || exit 0
if command -v setsid >/dev/null 2>&1;then
    setsid sh "$dir/session.sh" </dev/null >/dev/null 2>&1 &
else
    nohup sh "$dir/session.sh" </dev/null >/dev/null 2>&1 &
fi
exit 0
__FOLIO_FILES__
