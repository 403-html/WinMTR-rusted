# Code signing with SignPath Foundation

Unsigned `WinMTR.exe` builds trigger Windows SmartScreen's "Unknown publisher"
warning. [SignPath Foundation](https://signpath.org) signs open-source projects for
free. This page is the maintainer checklist; the public policy is the
"Code signing policy" section of the README, kept commented out until releases are signed.

Status: not signed. SignPath Foundation declined the first application (not enough
public visibility yet); reapply later.

## How it fits the release workflow

`.github/workflows/release.yml` builds x64, x86 and ARM64 on GitHub-hosted runners.
When the repository variable `SIGNPATH_ORGANIZATION_ID` is set, the `sign` job:

1. collects the three builds into one artifact named `unsigned`
   (a zip with `WinMTR-64/`, `WinMTR-32/`, `WinMTR-ARM64/`, each holding `WinMTR.exe`,
   `WinMTR-cli.exe`, `README.md`, `LICENSE`, `NOTICE`);
2. submits it with `signpath/github-action-submit-signing-request@v3`;
3. waits up to 2 hours for the request to be approved and signed in SignPath;
4. hands the signed files to the `publish` job, which zips and releases them.

Without the variable the `sign` job is skipped and the release is published unsigned,
as v1.0.0 was.

## Requirements (signpath.org/terms) and where they are met

| Requirement | Status |
|---|---|
| OSI license, no proprietary parts | GPL-2.0-only, all dependencies checked by `cargo deny` |
| Already released in the form to be signed | v1.0.0 |
| Functionality documented on the download page | README and release notes |
| "Code signing policy" with the SignPath sentence, roles and privacy note | README |
| Product name and version embedded in the exes | `crates/winmtr/build.rs`, `crates/winmtr-cli/build.rs` (ProductName `WinMTR-rusted`, FileVersion/ProductVersion = `Cargo.toml` version) |
| Built from source in a verifiable way, on GitHub-hosted runners | Release workflow |
| Every release manually approved for signing | Approval in SignPath's signing policy (plus optional `release-signing` environment reviewers) |
| MFA on GitHub and SignPath for every team member | Maintainer to confirm |

## One-time setup after SignPath approves the project

1. Apply at <https://signpath.org/apply>.
2. In SignPath, create the project (e.g. slug `WinMTR-rusted`), connect it to this
   GitHub repository as a trusted build system, and create a signing policy
   (e.g. `release-signing`) with yourself as approver.
3. Create an artifact configuration that signs the six exes inside the zip:

   ```xml
   <?xml version="1.0" encoding="utf-8"?>
   <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
     <zip-file>
       <pe-file path="WinMTR-64/WinMTR.exe" product-name="WinMTR-rusted">
         <authenticode-sign/>
       </pe-file>
       <pe-file path="WinMTR-64/WinMTR-cli.exe" product-name="WinMTR-rusted">
         <authenticode-sign/>
       </pe-file>
       <pe-file path="WinMTR-32/WinMTR.exe" product-name="WinMTR-rusted">
         <authenticode-sign/>
       </pe-file>
       <pe-file path="WinMTR-32/WinMTR-cli.exe" product-name="WinMTR-rusted">
         <authenticode-sign/>
       </pe-file>
       <pe-file path="WinMTR-ARM64/WinMTR.exe" product-name="WinMTR-rusted">
         <authenticode-sign/>
       </pe-file>
       <pe-file path="WinMTR-ARM64/WinMTR-cli.exe" product-name="WinMTR-rusted">
         <authenticode-sign/>
       </pe-file>
     </zip-file>
   </artifact-configuration>
   ```

   Check it against SignPath's artifact configuration editor; it validates the schema.
4. Create a SignPath API token for a user with submitter rights on that policy.
5. In GitHub, Settings → Secrets and variables → Actions:
   - secret `SIGNPATH_API_TOKEN`
   - variables `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`,
     `SIGNPATH_SIGNING_POLICY_SLUG`, and optionally `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`
     (empty uses the project's default configuration).
6. Optional extra gate: Settings → Environments → `release-signing` → Required reviewers.
7. Cut the next release as usual (version bump PR, merge, push the tag), then approve
   the signing request in SignPath when the workflow asks.
