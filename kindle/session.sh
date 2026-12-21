#!/bin/sh
# Outer recovery layer. The independent native supervisor owns the editor,
# power watcher and the ledger of temporary changes in this private directory.
set -u
umask 077
cd "$FOLIO_ROOT" || exit 1
app=./native-v2/folio
fb=/dev/fb0
[ -c "$fb" ] && [ -x "$app" ] || exit 1
lock=/tmp/folio-v2-session
mkdir "$lock" 2>/dev/null || exit 1
child=
export FOLIO_PANEL_BACKUP="$lock/panel"
export FOLIO_SLEEP_EVENT="$lock/sleep"
export FOLIO_PEN_MARKER="$lock/pen-on"
export FOLIO_HEARTBEAT="$lock/alive"
export FOLIO_SCRIBE_PROBE="$lock/scribe"
export FOLIO_SESSION="$lock"
restore() {
    trap '' INT HUP TERM
    trap - EXIT
    if [ -n "$child" ]; then
        kill -TERM "$child" 2>/dev/null
        n=0
        while kill -0 "$child" 2>/dev/null && [ "$n" -lt 5 ]; do
            sleep 1
            n=$((n+1))
        done
        kill -KILL "$child" 2>/dev/null
        wait "$child" 2>/dev/null
    fi
    # If the supervisor itself crashed, kernel parent-death signals release
    # the editor's input grabs. A fresh process replays only owned changes.
    if [ -f "$lock/armed" ] || [ -s "$lock/owned" ] || [ -e "$FOLIO_PEN_MARKER" ]; then
        echo 'Outer supervisor: checking emergency recovery'
        "$app" --recover-ui
    fi
    if [ -s "$lock/owned" ] || [ -e "$FOLIO_PEN_MARKER" ]; then
        echo 'Recovery incomplete. Restart the Kindle before opening Folio.'
        exit 1
    fi
    rm -f "$lock/panel" "$lock/alive" "$lock/sleep" "$lock/armed" "$lock/scribe" \
        "$lock/owned" "$lock/next" "$lock/notice" "$lock/quiet" "$lock/damage" \
        "$lock/runtime" "$lock/finished" "$lock/verify" "$lock/approved" "$lock/can-probe" \
        "$lock/request" "$lock/permit" "$lock/released" "$lock/power"
    rmdir "$lock"
    echo "Folio exit $(date)"
}
trap restore EXIT
trap 'exit 1' INT HUP TERM
exec >"$FOLIO_ROOT/folio-v2.log" 2>&1
echo "Folio Kindle 0.13.0-beta.2 start $(date)"
if pgrep -f '[r]eader.lua' >/dev/null 2>&1;then echo 'Close KOReader first';exit 1;fi
if [ -s /tmp/grimoire.launcher.pid ];then
    other=$(cat /tmp/grimoire.launcher.pid)
    case "$other" in ''|*[!0-9]*) ;; *) if kill -0 "$other" 2>/dev/null; then echo 'Close the other reader first';exit 1;fi;; esac
fi
# Only the fixed USB binary can choose the signed runtime. Keep the
# emergency path independent of the downloaded code and its update state.
unset FOLIO_SAFE_MODE FOLIO_RECOVER
export FOLIO_BOOTSTRAP_PROTOCOL=2
if [ -e "$FOLIO_ROOT/unclean-v2" ]; then export FOLIO_RECOVER=1;fi
"$app" --bootstrap &
child=$!
wait "$child"
status=$?
child=
if [ "$status" -eq 0 ];then rm -f "$FOLIO_ROOT/unclean-v2";fi
exit "$status"
