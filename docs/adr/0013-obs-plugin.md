# ADR-0013: OBS plugin

Status: accepted.

**Problem.** The system camera has one fixed size, so an upright phone gets bars in OBS, and the picture waits for the
steady rate of the camera.

**Decision.** `crates/lenny-obs` is an OBS source with the name Lenny. It takes the picture from named shared memory
(`crates/lenny-frames`), upright, cropped, in its own size, as soon as it is decoded.

- **The plugin creates the memory, the app only opens it.** No OBS, no memory, no work. The app looks once a second
  while a phone is live.
- **Three NV12 slots with a sequence number each.** The app never waits for OBS. A reader copies a picture, then checks
  that it stayed whole.
- **No state field.** A picture older than 1 s means no phone or no Lenny, and the source is empty.
- **Linux:** a file in `$XDG_RUNTIME_DIR/lenny/` and a futex. The last reader removes the file. OBS from Flatpak needs
  `flatpak override --user --filesystem=xdg-run/lenny:create com.obsproject.Studio`.
- **Windows:** `Local\` memory and two events. OBS as administrator and Lenny as a normal user can share it.
- **Bindings by hand**, checked against OBS 30 to 33: five functions and two structs. No libobs at build time.

**Not shared with the camera DLL.** That memory has fixed sizes that the camera app chooses, one reader, no wake-up and
the rights of a service. Only the idea of the slots is the same.
