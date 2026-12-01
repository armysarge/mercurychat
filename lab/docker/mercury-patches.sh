# Sourced by build-bundle.sh: which of MercuryChat's Mercury patches Mercury
# already has. MERCURY_PATCHES_UPSTREAM (lab/mercury-pin.env) lists a patch
# merged upstream as <patch file>=<upstream commit>. A Mercury whose history
# holds that commit has the change, so the patch is skipped rather than
# failing to apply; a Mercury without it, or without that commit at all, still
# gets the patch.

# The upstream commit recorded for patch file $1, or nothing.
patch_upstream() {
  local e
  for e in ${MERCURY_PATCHES_UPSTREAM:-}; do
    [ "${e%%=*}" = "$1" ] && { echo "${e#*=}"; return 0; }
  done
  return 0
}

# True when the Mercury checkout $1 already holds patch file $2's upstream commit.
patch_in_mercury() {
  local up
  up=$(patch_upstream "$2")
  [ -n "$up" ] && git -C "$1" merge-base --is-ancestor "$up" HEAD 2>/dev/null
}
