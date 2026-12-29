# Code signing policy

Windows preview builds from the **Windows GUI** workflow are unsigned. The release
workflow supports Authenticode signing. Integration is pending approval and setup.
No signing service or certificate is currently claimed for existing downloads.

The planned free signing provider is [SignPath.io](https://signpath.io/), with a
certificate issued to [SignPath Foundation](https://signpath.org/). Under that
arrangement the verified publisher would be **SignPath Foundation**. The developer
name **Cibitka** in the file details is descriptive metadata. Verify the digital
signature separately in Properties → Digital Signatures on the installer and the
player. [SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)
can still flag new downloads.

## Scope and responsibility

[Cibitka](https://github.com/Cibitka) maintains the repository and reviews
contributions. Release signing requests require approval by the project owner.
Only the Cibitube player and setup program are submitted for signing.
The installer includes third-party tools listed in `licenses/SOURCES.txt`.
These retain their upstream signatures, if present.

## Network privacy

Playback, sign-in, library sync and artwork use [Google and YouTube](https://policies.google.com/privacy).
Lyrics lookup may send track identifiers, titles and artist names to
[LRCLIB](https://lrclib.net/), [Better Lyrics](https://betterlyrics.org/) or
[LRCMux](https://lrcmux.dev/).
Update checks contact [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).
If Discord presence is enabled, playback details can appear on the user's
[Discord](https://discord.com/privacy) profile. Signing takes place on the build
server. The player does not send listener account data to SignPath.

## Release setup for maintainers

1. Review the [Foundation requirements](https://signpath.org/terms), enable MFA
   and [apply](https://signpath.org/apply). Confirm the roles and update this page
   after approval. Configure the [GitHub integration](https://docs.signpath.io/trusted-build-systems/github)
   for this repository and restrict signing to reviewed version tags.
2. In SignPath, configure a production signing policy requiring approval and
   timestamping. Create artifact configurations named
   [player](../packaging/windows/signpath-player.xml) and
   [installer](../packaging/windows/signpath-installer.xml) using the linked XML.
3. Restrict the GitHub environment `windows-release` to protected `v*` tags.
   Store a submitter-only token in the environment secret `SIGNPATH_API_TOKEN`.
   Set `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT` (project slug),
   `SIGNPATH_POLICY` (policy slug), `WINDOWS_PUBLISHER` (exact certificate simple
   name) and `WINDOWS_SIGNING_ENABLED=true` as Actions variables. Never put
   credentials in the repository.
4. The version tag must match Cargo.toml. Approve both requests after reviewing
   the source revision. The verified player goes into both packages. The second
   request covers the finished installer. A rejected or invalid signature stops
   the release. With no signing configuration at all, the preview is unsigned.
