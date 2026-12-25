# If macOS blocks Open 360 Link

The first time you open **Open 360 Link** from **Applications**, macOS may say **“Open 360 Link” Not Opened**. Apple hasn’t notarized the app, so macOS can’t verify that it’s free of malware. This can happen after installing from the disk image or the Homebrew cask.

Only continue if you trust your copy and got it from [GimbalDesk’s releases](https://github.com/GimbalDesk/open-360-link/releases/latest) or the [GimbalDesk Homebrew cask](https://github.com/GimbalDesk/homebrew-tap#install-the-mac-app).

If macOS says the app **will damage your computer**, is **damaged**, or contains malware, stop and follow [Apple’s security guidance](https://support.apple.com/en-us/102445).

## 1. Click Done

Choose **Done** to dismiss the warning and keep the app in Applications. **Move to Bin** removes it.

<img src="images/macos-not-opened.png" width="372" alt="The Open 360 Link verification warning with Done on the left and Move to Bin on the right.">

## 2. Allow this app in System Settings

Open **Apple menu → System Settings → Privacy & Security**. Scroll down to **Security** and click **Open Anyway** next to **Open 360 Link**. Leave **Allow applications from** unchanged.

<img src="images/macos-privacy-security.png" width="707" alt="Privacy & Security shows Open 360 Link was blocked to protect your Mac, with Open Anyway on the right.">

If the button is missing, try opening the app from Applications again, click **Done**, then return to **Privacy & Security**. On a managed Mac, your administrator may restrict this option.

## 3. Confirm Open Anyway

Check that the prompt names **Open 360 Link**. Click **Open Anyway** again (**Open** on some macOS versions). Enter your Mac password or use Touch ID if asked.

<img src="images/macos-confirm-open.png" width="372" alt="The confirmation dialog has Open Anyway between Move to Bin and Done.">

macOS remembers the exception for this copy. When the app opens, allow **Camera** access for live preview and **Microphone** access if you want to record sound.

[Back to installation](../README.md#install)
