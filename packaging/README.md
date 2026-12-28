# Making the installers

All of them are made on a Mac, and lie in `dist-app/` afterwards.

| Command | Makes | For |
|---|---|---|
| `scripts/windows.sh` | `Eyeline-Setup.exe` | Windows 10 and 11, x64 |
| `scripts/linux.sh` | `Eyeline-ARCH.deb` | Ubuntu, Debian, Linux Mint and their relatives |
| | `Eyeline-ARCH.tar.gz` | every other Linux: a folder that is unpacked and started with a double click |
| `scripts/macos-app.sh`, then `scripts/dmg.sh` | `Eyeline.dmg` | macOS 26 and later |

`ARCH` is `x86_64` or `aarch64`. They need `zig`, `cargo-zigbuild` and, for Windows, `makensis`.

## What has to be in `models/`

The models are not in the repository. `packaging/gather.sh` takes whole folders, and each has to have a `README.md` with its
makers and its licence. From these and the list of Rust crates it writes `LICENSES.txt`, which is in every package. It refuses a
`who` that has skipped the first of its two steps, and every file that it does not know (`packaging/only.sh`).

| Folder | What | From |
|---|---|---|
| `ears-new` | the ears: Parakeet Ultra in the format of ONNX Runtime | see its README |
| `who` | whose voice it is, in two steps: `python3 -I app/sound/round-voice.py voxceleb_resnet34_LM.onnx ROUND.onnx`, then `check-voice --lighten RUNTIME ROUND.onnx models/who` | huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM |
| `face` | where the eyes are, for clicking with them: `python3 -I app/gaze/face-model.py face_landmarker.task models/face` | storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task (3.8 MB, Apache 2.0) |
| `runtime/*` | the library of ONNX Runtime 1.32.0 for each system, with its `LICENSE` and `ThirdPartyNotices.txt` | github.com/microsoft/onnxruntime/releases |
| `runtime/windows-x64` | also `msvcp140.dll`, `msvcp140_1.dll`, `vcruntime140.dll` and `vcruntime140_1.dll`, 14.40 or later | see below |

The voice comes from `~/Library/Application Support/Eyeline/voice/phonon`, where `scripts/voice.sh` puts it.

ONNX Runtime needs Microsoft's C++ runtime, which not every Windows has. Those four files belong to it. Microsoft lets those bring
them along who have a licence for Visual Studio, so the downloads of this project are made without them
(`EYELINE_WITHOUT_RUNTIME=1 scripts/windows.sh`). On a computer that has the "Visual C++ Redistributable for Visual Studio 2015-2022 (x64)" they lie in
`C:\Windows\System32`. Without them the installer still works. It then looks whether the computer has them, and if not, it says
that Eyeline cannot listen or follow the eyes yet, and offers Microsoft's page, where one needs an administrator.

## Making a release

1. The same version in `Cargo.toml` and `app/Cargo.toml`, and both lock files made anew by cargo: the container is built with
   `--locked`.
2. The files, without Microsoft's four files and without a certificate, because everybody can read its name in the programs:

   ```bash
   EYELINE_WITHOUT_RUNTIME=1 scripts/windows.sh
   scripts/linux.sh
   env -u EYELINE_SIGN_IDENTITY scripts/macos-app.sh && env -u EYELINE_SIGN_IDENTITY scripts/dmg.sh
   ```
3. `gh release create vVERSION --draft`, and `gh release upload` for each file and for `SHA256SUMS`. Several at a time are much
   quicker than one after the other.
4. When all of them are there, the draft is published. That starts two checks on computers of GitHub: `package.yml` tries the
   container and publishes it, and `downloads.yml` installs the files as anybody would, and tries their ears and their voice.

## Size

The last build before version 1.1, in MB. Since then a second small model of 11 MB has come into the engine:

| | In the package | On the disk |
|---|---|---|
| The ears | 588 | 673 |
| The voice | 57 | 67 |
| Whose voice it is | 25 | 27 |
| Where the eyes are | 2 | 3 |
| ONNX Runtime | 7 to 13 | 21 to 35 |
| The three programs, with the first small model | 33 (Linux) | 54 (Linux) |
| **All of it** | **710** (Windows), **715 to 718** (Linux), **663** (Mac) | **about 860** (Linux) |

Nothing is in there twice. Only the ears could make a real difference: with numbers of 4 bits they would have about half the size,
but nobody has tried how well they then hear. If they were fetched at the first start, the package would have about 130 MB, but
then they need a place on the web.

## What a person sees

### Windows

The installer is not signed, because the certificate for that costs money every year. So Windows warns:

1. The browser may say that `Eyeline-Setup.exe` "isn't commonly downloaded". Edge: the three dots beside the file, **Keep**, then
   **Show more**, **Keep anyway**. Chrome: the arrow beside the file, **Keep**.
2. After the double click a blue window says **"Windows protected your PC"**. Click **More info**, then **Run anyway**.
3. No administrator is asked for. A green bar runs for some seconds, then **Finish** opens Eyeline.
4. On some new computers "Smart App Control" is on. It says that it "blocked an app that may be unsafe" and has no button to go
   on. Only a signed installer runs there.

To remove it: Settings, Apps, Installed apps, Eyeline, Uninstall. It asks whether the choices and notes should go too. If not,
only the folder `.eyeline` in the person's own folder stays.

### Linux

The `.deb` opens in the software app of the system with a double click. Ubuntu says that it comes from a third party and asks for
the password. Then Eyeline is in the menu of the apps. It is removed there too, and only `~/.eyeline` stays.

The `.tar.gz` is unpacked with a double click. In the folder, a double click on **Open Eyeline** starts it, and from then on it is
in the menu too. It is removed by deleting the folder.

### An old computer

The ears and the voice work best on processors with AVX2, which PCs have had since about 2013. On a processor without it, and
once for each version on every Windows, the eye first tries both in another process (`app/eye/src/strength.rs`):

- It crashes: the eye says why it cannot listen and speak, and can still be typed to.
- Only the voice is slower than speech: the eye listens, and what it says is shown and not spoken.

How quick the ears are, they measure by themselves on every computer (`app/sound/src/speed.rs`). Slow ones read only in the pauses,
and those that are too slow say so.

A computer can be busy for a whole start, so what was too slow is tried again at the next two starts. Only then it is believed
until the next version.
