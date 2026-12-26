Release checklist (`docs/spec/docs/06-git-and-release-workflow.md` §8):

- [ ] All gates are green
- [ ] `release.yml` ran by hand on this branch (a dry run), and its packages were installed and removed
      on the three systems (`docs/manual-verification.md`, *Packages and updates*)
- [ ] The environment `release` has a reviewer and the two secrets, the repository none (`docs/release/signing.md`)
- [ ] Typometer latency recorded
- [ ] Memory numbers of the reference scenario are in the notes
- [ ] Known issues are listed
