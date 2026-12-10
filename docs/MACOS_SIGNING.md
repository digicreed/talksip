# macOS code signing and notarization

Without an Apple certificate the macOS build gets an *ad-hoc* signature. It
runs, but macOS blocks it the first time: the user has to open
System Settings → Privacy & Security and choose **Open Anyway**. With a
Developer ID certificate and notarization that warning goes away.

The *Linux and macOS build* workflow signs and notarizes by itself as soon
as these repository secrets exist (GitHub → the repository → Settings →
Secrets and variables → Actions → New repository secret). Until then those
steps are skipped.

| Secret | What it is |
| --- | --- |
| `APPLE_CERTIFICATE` | The "Developer ID Application" certificate with its private key, exported as a `.p12` file and base64 encoded |
| `APPLE_CERTIFICATE_PASSWORD` | The password chosen when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | The certificate's name, for example `Developer ID Application: Talkloop LLC (ABCDE12345)` |
| `APPLE_ID` | The Apple ID (email) of the developer account |
| `APPLE_PASSWORD` | An *app-specific password* for that Apple ID, not the account password |
| `APPLE_TEAM_ID` | The 10-character Team ID |

The first three sign the app; the last three notarize it. Signing works
without notarization, but macOS still warns until both are in place.

## Getting them without a Mac

1. **Team ID**: <https://developer.apple.com/account> → Membership details.
2. **Certificate.** A certificate request is needed first. In Git Bash on
   Windows:

   ```sh
   openssl genrsa -out developer-id.key 2048
   openssl req -new -key developer-id.key -out developer-id.csr -subj "/CN=Talk SIP Developer ID"
   ```

   At <https://developer.apple.com/account/resources/certificates/add>
   choose **Developer ID Application**, upload `developer-id.csr` and
   download the resulting `developer_id_application.cer`. Only the account
   holder can create this kind of certificate. Then:

   ```sh
   openssl x509 -inform DER -in developer_id_application.cer -out developer-id.pem
   openssl pkcs12 -export -legacy -inkey developer-id.key -in developer-id.pem -out developer-id.p12
   base64 -w0 developer-id.p12 > developer-id.p12.txt
   ```

   The export asks for a password: that is `APPLE_CERTIFICATE_PASSWORD`.
   The contents of `developer-id.p12.txt` are `APPLE_CERTIFICATE`. The name
   for `APPLE_SIGNING_IDENTITY` is shown by:

   ```sh
   openssl x509 -in developer-id.pem -noout -subject
   ```

   (the part after `CN=`).
3. **App-specific password**: <https://account.apple.com> → Sign-In and
   Security → App-Specific Passwords.

Keep `developer-id.key` and `developer-id.p12` somewhere safe and out of
the repository; delete `developer-id.p12.txt` once the secret is saved.

These steps have not been run for this project yet.
