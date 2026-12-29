import { done, equal, test } from "./assert.js";
import { Signal, SignalWatch } from "../../web/signal.js";

const levels = (...times) => {
  const signal = new Signal();
  return times.map(time => signal.add(time).level);
};

test("quick answers are good, late ones are slow, and none means lost", () => {
  equal(levels(30), ["good"]);
  equal(levels(250), ["good"]);
  equal(levels(251), ["slow"]);
  equal(levels(null), ["lost"]);
});

test("a single late answer changes nothing", () => {
  equal(levels(40, 45, 900, 50, 40), ["good", "good", "good", "good", "good"]);
  equal(levels(40, 45, 900, 800), ["good", "good", "good", "slow"]);
});

test("a missing answer shows at once, and so does the next one that arrives", () => {
  equal(levels(40, 45, null, 40), ["good", "good", "lost", "good"]);
  equal(levels(900, 900, null, 40), ["slow", "slow", "lost", "good"]);
});

test("gives the usual time in whole milliseconds", () => {
  const signal = new Signal();
  signal.add(40.4);
  signal.add(300);
  equal(signal.add(52.6), { level: "good", ms: 53 });
  equal(signal.add(null), { level: "lost", ms: null });
});

// The watch asks again and again. `answers` holds what comes back.
function watch(answers) {
  const shown = [];
  let next = null;
  const signalWatch = new SignalWatch({
    ask: async () => {
      const answer = answers.shift();
      if (answer instanceof Promise) return answer;
      if (answer === undefined) throw new Error("no answer");
      return answer;
    },
    show: ({ level }) => shown.push(level),
    later: run => {
      next = run;
      return 1;
    },
    cancel: () => (next = null),
  });
  const settle = async () => { for (let i = 0; i < 10; i += 1) await null; };
  return { signalWatch, shown, settle, tick: async () => { next?.(); await settle(); } };
}

const asks = watch([20, undefined, 20]);
asks.signalWatch.start();
await asks.settle();
await asks.tick();
await asks.tick();
test("keeps asking, also after an answer is missing", () => {
  equal(asks.shown, ["good", "lost", "good"]);
});

let answerLate;
const stops = watch([new Promise(resolve => (answerLate = resolve)), 20]);
stops.signalWatch.start();
stops.signalWatch.stop();
answerLate(20);
await stops.settle();
await stops.tick();
stops.signalWatch.check();
await stops.settle();
test("shows nothing any more after it was stopped", () => equal(stops.shown, []));

const checks = watch([20, undefined]);
checks.signalWatch.start();
await checks.settle();
checks.signalWatch.check();
await checks.settle();
test("can ask at once, for example when the phone says it's offline", () => {
  equal(checks.shown, ["good", "lost"]);
});

done();
