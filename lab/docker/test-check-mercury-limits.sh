#!/usr/bin/env bash
# Tests for check-mercury-limits.sh on small made-up source trees.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fails=0

# tree <dir>: the values of Mercury 1.9.26, in the shapes its source has them.
tree() {
  mkdir -p "$1/datalink_arq" "$1/modem"
  cat > "$1/datalink_arq/carousel.c" <<'EOF'
#ifndef MAX_KEYDOWN_MS
#define MAX_KEYDOWN_MS   30000    /* airtime cap per round                  */
#endif
#define CARRIER_HOLD_MAX_MS (MAX_KEYDOWN_MS + GUARD_MS)
EOF
  cat > "$1/datalink_arq/arq_protocol.c" <<'EOF'
static const int unrelated[] = { 1, 99 };

const arq_mode_timing_t arq_mode_table[] = {
    /*  freedv_mode           frame_dur  retry_interval  payload */
    {  FREEDV_MODE_DATAC16,   3.74f,     8.0f,           14   },
    /* A comment over two lines, with { braces, 77.0f } and
     * a number of its own. */
    {  MERCURY_MODE_MFSK_N32, 27.00f,    32.0f,          98   },
};
const int after = 1;
EOF
  cat > "$1/modem/modem.c" <<'EOF'
#define MODEM_TUNE_MAX_S         60       /* hard unkey deadline (seconds)    */
EOF
}

# expect <name> <exit status> <text in the output> [<file> <sed script>]
expect() {
  local name=$1 want=$2 text=$3 dir="$work/$1" out status=0
  tree "$dir"
  if [ $# -gt 3 ]; then sed -i "$5" "$dir/$4"; fi
  out=$(bash "$here/check-mercury-limits.sh" "$dir" 2>&1) || status=$?
  if [ "$status" = "$want" ] && grep -qF -- "$text" <<<"$out"; then
    echo "ok $name"
  else
    echo "FAIL $name: exit $status (wanted $want), output: $out"
    fails=$((fails + 1))
  fi
}

table=datalink_arq/arq_protocol.c
carousel=datalink_arq/carousel.c
expect as_released 0 "ok Mercury's transmissions"
expect at_the_threshold 0 "ok " $table 's/27.00f/40.0f/'
expect long_round 3 "MAX_KEYDOWN_MS is 45000" $carousel 's/30000 /45000 /'
expect long_frame 3 "MERCURY_MODE_MFSK_N32" $table 's/27.00f/41.00f/'
expect long_tune 3 "MODEM_TUNE_MAX_S is 90" modem/modem.c 's/ 60 / 90 /'
expect no_round_cap 3 "MAX_KEYDOWN_MS not found" $carousel '/^#define MAX_KEYDOWN_MS/d'
expect no_tune_cap 3 "MODEM_TUNE_MAX_S not found" modem/modem.c 'd'
expect second_definition 3 "MAX_KEYDOWN_MS" $carousel '$a #define MAX_KEYDOWN_MS 90000'
expect computed_round_cap 3 "MAX_KEYDOWN_MS" $carousel 's/30000 /(60 * 1000) /'
expect empty_table 3 "no rows" $table '/^    {/d'
expect no_table 3 "arq_mode_table not found" $table 's/arq_mode_table/other_table/'
expect macro_duration 3 "cannot read" $table 's/27.00f/N32_SECONDS/'
expect macro_row 3 "cannot read" $table 's/^    {  FREEDV_MODE_DATAC16.*/    ROW(DATAC16),/'
expect two_rows_on_a_line 3 "MODE_B" $table 's/^    {  FREEDV_MODE_DATAC16.*/    { MODE_A, 1.0f }, { MODE_B, 50.0f },/'

tree "$work/gone" && rm "$work/gone/modem/modem.c"
status=0
out=$(bash "$here/check-mercury-limits.sh" "$work/gone" 2>&1) || status=$?
if [ $status = 3 ] && grep -qF "modem/modem.c not found" <<<"$out"; then
  echo "ok missing_file"
else
  echo "FAIL missing_file: exit $status, output: $out"
  fails=$((fails + 1))
fi

[ $fails = 0 ] || { echo "$fails case(s) failed"; exit 1; }
echo "check-mercury-limits tests: all pass"
