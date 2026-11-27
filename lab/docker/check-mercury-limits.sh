#!/usr/bin/env bash
# check-mercury-limits.sh <mercury source dir>
#
# Built-in radio control stops any transmission after 60 s. Fail a bundle build
# whose Mercury could transmit for long enough to come near that: a data round
# (MAX_KEYDOWN_MS) or any mode's single frame over 40 s, or a tuning carrier
# over 60 s. A value that cannot be found or read fails too: a newer Mercury
# that moved it needs a person to look.
#
# Exit 0 with one "ok" line, or 3 with "FAIL <reason>" on stderr.
set -euo pipefail
src=${1:?usage: check-mercury-limits.sh <mercury source dir>}

fail() { echo "FAIL $*" >&2; exit 3; }
for f in datalink_arq/carousel.c datalink_arq/arq_protocol.c modem/modem.c; do
  [ -f "$src/$f" ] || fail "$f not found in Mercury's source: the transmit limits cannot be checked"
done

# The file without its comments.
code() {
  tr -d '\r' < "$1" | awk '
    {
      line = $0; out = ""
      while (length(line)) {
        if (inside) {
          i = index(line, "*/")
          if (!i) break
          line = substr(line, i + 2); inside = 0
          continue
        }
        i = index(line, "/*"); j = index(line, "//")
        if (j && (!i || j < i)) { out = out substr(line, 1, j - 1); break }
        if (!i) { out = out line; break }
        out = out substr(line, 1, i - 1) " "; line = substr(line, i + 2); inside = 1
      }
      print out
    }'
}

# define <file> <name> <most>: every definition of <name> is a plain number, no
# more than <most>.
define() {
  local values v
  values=$(code "$src/$1" | sed -nE "s/^[[:space:]]*#[[:space:]]*define[[:space:]]+$2[[:space:]]+(.*[^[:space:]])[[:space:]]*\$/\1/p")
  [ -n "$values" ] || fail "$2 not found in $1"
  while IFS= read -r v; do
    [[ $v =~ ^[0-9]{1,9}$ ]] || fail "cannot read $2 in $1: it is '$v'"
    [ "$v" -le "$3" ] || fail "$2 is $v, over $3: Mercury could transmit too long for the 60 s limit"
  done <<<"$values"
}

define datalink_arq/carousel.c MAX_KEYDOWN_MS 40000
define modem/modem.c MODEM_TUNE_MAX_S 60

rows=$(code "$src/datalink_arq/arq_protocol.c" | awk '
  !inside && /arq_mode_table[ \t]*\[[^]]*\][ \t]*=/ { inside = 1; found = 1; sub(/.*=/, "") }
  inside {
    end = index($0, "};")
    if (end) { body = body " " substr($0, 1, end - 1); inside = 0 } else body = body " " $0
  }
  END {
    if (!found || inside) { print "missing"; exit }
    sub(/^[ \t]*\{/, "", body)
    # Each {...} is a row; anything else but commas is something unreadable.
    while (match(body, /\{[^{}]*\}/)) {
      between = substr(body, 1, RSTART - 1)
      row = substr(body, RSTART + 1, RLENGTH - 2)
      body = substr(body, RSTART + RLENGTH)
      gsub(/[ \t,]/, "", between)
      if (between != "") print "bad " between
      n = split(row, field, ",")
      name = field[1]; seconds = field[2]
      gsub(/[ \t]/, "", name); gsub(/[ \t]/, "", seconds)
      if (n < 2 || seconds !~ /^[0-9]+(\.[0-9]*)?[fF]?$/) { print "bad " name " " seconds; continue }
      sub(/[fF]$/, "", seconds)
      print (seconds + 0 > 40 ? "long " : "row ") name " " seconds
    }
    gsub(/[ \t,]/, "", body)
    if (body != "") print "bad " body
  }')

[ "$rows" != missing ] || fail "arq_mode_table not found in datalink_arq/arq_protocol.c"
bad=$(grep -m1 '^bad ' <<<"$rows" || true)
[ -z "$bad" ] || fail "cannot read a row of arq_mode_table: ${bad#bad }"
long=$(grep -m1 '^long ' <<<"$rows" || true)
if [ -n "$long" ]; then
  read -r _ name seconds <<<"$long"
  fail "$name has a ${seconds} s frame, over 40: Mercury could transmit too long for the 60 s limit"
fi
count=$(grep -c '^row ' <<<"$rows" || true)
[ "$count" -gt 0 ] || fail "arq_mode_table has no rows"

echo "ok Mercury's transmissions: data round and $count modes' frames within 40 s, tuning within 60 s"
