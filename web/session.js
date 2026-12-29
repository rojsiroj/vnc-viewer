// One connection to the Mac, from sign-in until it ends.
import { toMacKeysym } from "./keyboard.js";
import RFB from "./vendor/novnc/core/rfb.js";

const MAC_SIGN_IN = 30;
const SCREEN_SHARING_OFF = 4001; // Close code sent by the helper.
const CONNECT_LIMIT_MS = 15000;

class MacRFB extends RFB {
  sawSignInTypes = false;
  offersMacSignIn = false;

  // Accept only the Mac username and password. The VNC password leads to a separate login screen.
  // This is a private noVNC method, so check it again whenever noVNC is updated.
  _isSupportedSecurityType(type) {
    this.sawSignInTypes = true;
    this.offersMacSignIn ||= type === MAC_SIGN_IN;
    return type === MAC_SIGN_IN;
  }

  sendKey(keysym, code, down) {
    super.sendKey(toMacKeysym(keysym), code, down);
  }
}

/** Starts a connection. `onEnd` runs once, with what `describeEnd` needs. */
export function openSession({ target, url, username, password, onConnect, onEnd }) {
  const end = {
    userQuit: false,
    securityFailed: false,
    noMacSignIn: false,
    screenSharingOff: false,
    everConnected: false,
  };
  let timedOut = false;

  const socket = new WebSocket(url);
  socket.addEventListener("close", event => {
    end.screenSharingOff = event.code === SCREEN_SHARING_OFF;
  });

  const rfb = new MacRFB(target, socket, { credentials: { username, password } });
  rfb.scaleViewport = true;

  const limit = setTimeout(() => {
    timedOut = true;
    rfb.disconnect();
  }, CONNECT_LIMIT_MS);

  rfb.addEventListener("connect", () => {
    clearTimeout(limit);
    end.everConnected = true;
    onConnect();
  });
  rfb.addEventListener("securityfailure", () => {
    end.securityFailed = true;
  });
  rfb.addEventListener("disconnect", () => {
    clearTimeout(limit);
    end.noMacSignIn = rfb.sawSignInTypes && !rfb.offersMacSignIn;
    // Some servers hang up on a wrong password instead of saying so.
    if (rfb.offersMacSignIn && !end.everConnected && !timedOut) end.securityFailed = true;
    onEnd(end);
  });

  return {
    rfb,
    quit() {
      end.userQuit = true;
      rfb.disconnect();
    },
  };
}
