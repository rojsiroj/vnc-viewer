import { Connection } from "../../web/connection.js";
import { done, equal, test } from "./assert.js";

/** Records what the page was told, and lets a test decide how each session goes. */
function setUp() {
  const page = { isConnecting: false, shown: null, message: undefined };
  const sessions = [];
  const open = options => {
    const session = { ...options, rfb: { number: sessions.length + 1 }, hasQuit: false };
    session.quit = () => (session.hasQuit = true);
    sessions.push(session);
    return session;
  };
  const connection = new Connection(open, {
    connecting: isConnecting => (page.isConnecting = isConnecting),
    connected: rfb => (page.shown = rfb.number),
    ended: message => (page.message = message && message.title),
  });
  return { page, sessions, connection };
}

test("Quit while connecting makes the sign-in form usable again", () => {
  const { page, sessions, connection } = setUp();
  connection.signIn("me", "secret");
  equal(page.isConnecting, true);
  connection.quit();
  equal([page.isConnecting, page.message, sessions[0].hasQuit], [false, null, true]);
});

test("Quit while reconnecting does too", () => {
  const { page, sessions, connection } = setUp();
  connection.signIn("me", "secret");
  sessions[0].onConnect();
  sessions[0].onEnd({ everConnected: true });
  equal([page.isConnecting, page.message], [false, "Connection lost"]);
  connection.connect();
  equal(page.isConnecting, true);
  connection.quit();
  equal([page.isConnecting, page.message], [false, null]);
});

test("Reconnect uses the same username and password", () => {
  const { sessions, connection } = setUp();
  connection.signIn("me", "secret");
  sessions[0].onConnect();
  sessions[0].onEnd({ everConnected: true });
  connection.connect();
  equal([sessions[1].username, sessions[1].password], ["me", "secret"]);
});

test("Quit, a failed sign-in and going back all forget the password", () => {
  const leave = [
    ({ connection }) => connection.quit(),
    ({ sessions }) => sessions[0].onEnd({ securityFailed: true }),
    ({ sessions, connection }) => {
      sessions[0].onEnd({ everConnected: true });
      connection.forget();
    },
  ];
  for (const how of leave) {
    const state = setUp();
    state.connection.signIn("me", "secret");
    how(state);
    state.connection.connect();
    equal(state.sessions[1].password, "");
  }
});

test("news from an old session is ignored", () => {
  const { page, sessions, connection } = setUp();
  connection.signIn("me", "secret");
  connection.quit();
  connection.signIn("me", "secret");
  sessions[0].onConnect();
  sessions[0].onEnd({ everConnected: true });
  equal([page.isConnecting, page.shown, page.message], [true, null, null]);
  sessions[1].onConnect();
  equal([page.isConnecting, page.shown, connection.rfb.number], [false, 2, 2]);
});

test("nothing from the session is kept afterwards", () => {
  const { sessions, connection } = setUp();
  connection.signIn("me", "secret");
  sessions[0].onConnect();
  connection.quit();
  equal(connection.rfb, null);
});

done();
