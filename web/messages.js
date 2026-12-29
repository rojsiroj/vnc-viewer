// Which message to show when a connection ends. The first matching reason wins.
export function describeEnd({ userQuit, securityFailed, noMacSignIn, screenSharingOff, everConnected }) {
  if (userQuit) return null;
  if (securityFailed) {
    return {
      title: "Sign-in failed",
      body: "Check your Mac username and password.",
      action: "signin",
    };
  }
  if (noMacSignIn) {
    return {
      title: "Mac sign-in isn't available",
      body: "Check the Screen Sharing settings on the Mac.",
      action: "signin",
    };
  }
  if (screenSharingOff) {
    return {
      title: "Screen Sharing is off",
      body: "Turn it on in System Settings > General > Sharing on the Mac.",
      action: "retry",
    };
  }
  if (!everConnected) {
    return {
      title: "Can't reach the Mac",
      body: "Check that Tailscale is on and the Mac is running.",
      action: "retry",
    };
  }
  return {
    title: "Connection lost",
    body: "The Mac may be off or away from the network.",
    action: "reconnect",
  };
}
