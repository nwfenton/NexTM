# Governance

This document says how NexTM is run: who decides, how changes are made and
released, and the rules that protect the people who use it. It is short on
purpose. The project owner can change it, and changes are recorded in the
history like any other file.

## 1. Purpose and scope

NexTM is a reader for technical manuals in `.iads` packages. It aims to be fast,
to show what the manual's author published, and to work from the keyboard and by
touch. It does not aim to author or edit manuals.

**Military viewer standard.** MIL-STD-40051E makes IADS the only authorised
Army viewer for interactive manuals (paragraph 1.7). NexTM must never be
described as compliant or authorised. The most that may be said is that it
follows the 40051E viewer functionality and display rules, with these
exceptions, which any such statement must list: it has no deficiency or
improvement reporting (including filling in DA Form 2028), and it has no
automated logistics (parts requisitions, fault status reporting, supply links).
Its parts cart and Excel export are its own and are not part of the standard.

## 2. Roles

| Role | Who | What they do |
|---|---|---|
| **Owner** | The person who created and holds the repository (Nathan Fenton, `nwfenton`). | Final say on direction, releases, licence and this document. Adds and removes maintainers. |
| **Maintainers** | People the owner has asked to help. | Review and merge changes, triage issues, make releases when the owner asks. |
| **Contributors** | Anyone who sends an issue or a change. | Describe a problem, propose a change, and respond to review. |

Roles are given by the owner and can be removed by the owner. A person who
contributes steadily and carefully may be invited to become a maintainer.

## 3. How decisions are made

* **Small changes** (fixes, wording, tests, comments) are decided by the
  reviewing maintainer.
* **Larger changes** (a new feature, a change to how something looks or works, a
  new dependency, a new platform) start as an issue so the idea can be talked
  through before work is done. The owner decides after discussion, aiming for
  agreement; if there is none, the owner's decision stands.
* **Rules taken from the original reader** are recorded in `MECHANICS.md` and
  `mechanics.json`. If a change alters one, update both files, say where the
  value was found, and mark a value "estimated" only after looking for it.
* **Anything published by a manual's author** should be readable in NexTM. If it
  is not supported, that is a bug to be fixed, not a feature request to decline.

## 4. Making a change

1. Open an issue for anything larger than a small fix.
2. Make the change on a branch. Keep it to one purpose.
3. Keep the code's comments true: every file, function and type is documented,
   sections are marked with banners, and long functions have paragraph comments.
   The conventions are in `docs/DEVELOPMENT.md`.
4. Add or update a test for new behaviour. Window behaviour belongs in
   `src/ui/clicks.rs`.
5. Run `cargo build` and `cargo test`. All checks must pass.
6. If you change something a person sees or does, update `docs/USER_MANUAL.md`
   (the program shows it under **Help → User Manual**) and the Release Notes box.
7. Open a pull request that says what changed and why. A maintainer reviews it;
   it is merged once it is understood, tested, and in keeping with this document.

Reviews are about the work, not the person. Be patient and specific.

## 5. Manuals and data

This is the most important rule.

* Technical manuals are export-controlled (distribution-restricted). **Never
  commit, attach or post a manual, a piece of one, an index or extract made from
  one, or a picture of one.** That includes screenshots taken while testing, and
  text copied from a manual into an issue, a test, a comment or a commit message.
* Tests and examples use the made-up practice manual or small invented data.
* `.gitignore` excludes `*.iads`, screenshots, and check folders. It cannot see
  inside other files, so look before you commit.
* If a manual's content is committed by mistake, tell the owner at once. The
  content must be removed from the whole history, not only from the latest
  version, and anyone who copied it asked to delete it.
* NexTM only reads manual files and keeps its own data (history, notes, indexes)
  in the person's user folder. It does not send anything over a network. A change
  that adds network use needs the owner's approval first.
* Personal details (names, email addresses, accounts) stay out of the code and
  documents; use placeholders such as `<owner>`.

## 6. Security and reporting problems

* Report a problem that could expose manual contents or personal data
  **privately** to the owner (through the repository's private security
  reporting if it is switched on, otherwise by contacting the owner directly),
  not in a public issue.
* Give the steps to reproduce it, but not any manual content.
* The owner will acknowledge it, fix it, and say what was fixed once a corrected
  version is out.
* Signing keys and passwords are never committed. Android signing keys are kept
  by the owner outside the repository.

## 7. Releases and versions

* Versions are `MAJOR.MINOR.PATCH`, counted as the owner has set out: the last
  number rises for format corrections and minor bug fixes, the middle one for new
  features and widespread changes to the interface, and the first for new major
  capabilities.
* The version is set in one place, `Cargo.toml`. (1.3.2 was numbered by the owner
  as a last-digit step although it carries new features, which this rule would
  have counted as 1.4.0.)
* A release is a commit that sets the version and adds its Release Notes entry,
  followed by one GitHub release for each system (`android-v1.3.0`,
  `windows-v1.3.0`, and so on) with its file attached. The first tag is `v1.0.0`.
* Only the owner (or a maintainer the owner names) makes a release.
* Build output and the Android file are made from a tag; they are not
  committed.
* A platform is described as supported only once it has been run. Today that is
  Windows and Android (on one tablet); Linux builds, passes its tests and starts
  (checked on 1.3.1) but has had little hands-on use. Release notes must say so honestly.

## 8. Conduct

Be kind and be clear. Disagree with ideas, not people. Do not harass anyone or
publish anyone's private information. The owner may remove comments, close
issues or pull requests, and bar people who do not follow this.

## 9. Licence

The code is under the MIT License (see `LICENSE`). By sending a change, a contributor
agrees that it is released under the same terms. The name NexTM and its icon are
not covered by the licence; see `TRADEMARKS.md`. Changing the licence is the
owner's decision.

## 10. Changing this document

The owner may change this document at any time. Anyone may propose a change by
pull request; the owner decides.
