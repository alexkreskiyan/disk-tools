# A version's flow, as agent-kit's: `ci/release.sh` holds the logic, kb/guides (releasing) the why.
# `bump` and `tag` push what only owners may push (`release-v*`, `v*`); `rc` and `finish` my-bot may.

# Recipes run at the repository root, where ci/release.sh expects to stand.
set working-directory := ".."

_default:
    @just --list release

# Open version X.Y.Z from a clean main equal to origin/main: its branch, the workspace's version, the kb iteration, a draft PR into main
bump version:
    ci/release.sh bump {{version}}

# Tag the version's branch head vX.Y.Z-rc.N: a rehearsal CI publishes as a prerelease
rc n:
    ci/release.sh rc {{n}}

# Mark the version's PR ready: nothing open into the branch, nothing planned into its iteration, CI green on its head
finish:
    ci/release.sh finish

# Tag vX.Y.Z on main once the version is merged into it fast-forward: CI builds and publishes it
tag:
    ci/release.sh release

# The flow's own tests: a throwaway repository, a stand-in for the studio's set
test:
    ci/release-test.sh
    ci/publish-test.sh
