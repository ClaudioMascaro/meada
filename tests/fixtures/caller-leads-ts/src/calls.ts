import { Runner, runner, tick } from "./runner";

export function through(it: Runner) {
  it.open(); it.open();
}

export function reopen(it) {
  it.reopen();
}

export function direct() {
  runner.open();
}

export function weak(it) {
  it.start();
  it.close();
}

export function handed(every) {
  every(tick);
}
