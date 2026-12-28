import { Runner, runner, tick } from "./runner";

export function through(it: Runner) {
  it.open(); it.open();
}

export function reopen(it) {
  it.reopen();
}

export function direct() {
  runner.idle();
}

export function weak(it) {
  it.start();
  it.close();
}

export function handed(every) {
  every(tick);
}

export function rest(it) {
  it.idle();
}
