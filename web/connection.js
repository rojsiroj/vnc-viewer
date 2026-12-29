// Keeps track of the current connection. The password lives only here, and only until Quit.
import { describeEnd } from "./messages.js";

export class Connection {
  #open;
  #page;
  #session = null;
  #username = "";
  #password = "";

  /**
   * `open(options)` starts a session, as `openSession` does. `page` shows what happens:
   * `connecting(isConnecting)`, `connected(rfb)` and `ended(message)`, where null means no message.
   */
  constructor(open, page) {
    this.#open = open;
    this.#page = page;
  }

  /** noVNC's side of the connection, or null when there is none. */
  get rfb() {
    return this.#session?.rfb ?? null;
  }

  signIn(username, password) {
    this.#username = username;
    this.#password = password;
    this.connect();
  }

  /** Connects, or connects again with the same username and password. */
  connect() {
    this.#page.connecting(true);
    const session = this.#open({
      username: this.#username,
      password: this.#password,
      // After Quit, the old session may still report something. Ignore it.
      onConnect: () => {
        if (this.#session !== session) return;
        this.#page.connecting(false);
        this.#page.connected(session.rfb);
      },
      onEnd: end => {
        if (this.#session === session) this.#finish(describeEnd(end));
      },
    });
    this.#session = session;
  }

  quit() {
    const session = this.#session;
    this.#finish(null);
    session?.quit();
  }

  forget() {
    this.#password = "";
  }

  #finish(message) {
    this.#session = null;
    if (!message || message.action === "signin") this.forget();
    this.#page.connecting(false);
    this.#page.ended(message);
  }
}
