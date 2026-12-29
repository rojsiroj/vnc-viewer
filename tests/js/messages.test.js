import { describeEnd } from "../../web/messages.js";
import { done, equal, test } from "./assert.js";

test("says nothing when the user quit", () => {
  equal(describeEnd({ userQuit: true, everConnected: true }), null);
});

test("a wrong password goes back to sign-in", () => {
  equal(describeEnd({ securityFailed: true }), {
    title: "Sign-in failed",
    body: "Check your Mac username and password.",
    action: "signin",
  });
});

test("explains when the Mac only offers the VNC password", () => {
  equal(describeEnd({ noMacSignIn: true }), {
    title: "Mac sign-in isn't available",
    body: "Check the Screen Sharing settings on the Mac.",
    action: "signin",
  });
});

test("explains when Screen Sharing is off", () => {
  equal(describeEnd({ screenSharingOff: true }), {
    title: "Screen Sharing is off",
    body: "Turn it on in System Settings > General > Sharing on the Mac.",
    action: "retry",
  });
});

test("points at Tailscale when it never connected", () => {
  equal(describeEnd({ everConnected: false }), {
    title: "Can't reach the Mac",
    body: "Check that Tailscale is on and the Mac is running.",
    action: "retry",
  });
});

test("offers to reconnect after a dropped connection", () => {
  equal(describeEnd({ everConnected: true }), {
    title: "Connection lost",
    body: "The Mac may be off or away from the network.",
    action: "reconnect",
  });
});

test("the first matching reason wins", () => {
  equal(describeEnd({ userQuit: true, securityFailed: true }), null);
  equal(describeEnd({ securityFailed: true, noMacSignIn: true }).title, "Sign-in failed");
});

done();
