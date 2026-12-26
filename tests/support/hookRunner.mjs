// Enough of React's hooks to run a data hook by hand: state, refs, memos and effects with their
// dependencies. A change of state paints again on the next turn.
/** `attach` receives what was painted before the effects run: there a component gets its elements. */
export function hookRunner(attach = () => {}) {
  let cursor = 0, hook, scheduled = false, closed = false;
  const slots = [], effects = [];
  const same = (left, right) => !!left && !!right && left.length === right.length && left.every((value, index) => Object.is(value, right[index]));
  const react = {
    useState(initial) {
      const at = cursor++;
      if (!(at in slots)) slots[at] = typeof initial === "function" ? initial() : initial;
      return [slots[at], value => {
        const next = typeof value === "function" ? value(slots[at]) : value;
        if (Object.is(next, slots[at])) return;
        slots[at] = next;
        schedule();
      }];
    },
    useRef(initial) { return slots[cursor++] ??= { current: initial }; },
    useMemo(make, deps) {
      const at = cursor++;
      if (!same(slots[at]?.deps, deps)) slots[at] = { deps, value: make() };
      return slots[at].value;
    },
    useEffect(run, deps) {
      const at = cursor++, old = slots[at];
      if (!same(old?.deps, deps)) effects.push(() => { old?.cleanup?.(); slots[at] = { deps, cleanup: run() }; });
    },
  };
  react.useLayoutEffect = react.useEffect;
  const runner = {
    react, result: null, paints: [],
    render(next = hook) {
      hook = next; cursor = 0;
      runner.result = hook();
      runner.paints.push(runner.result);
      attach(runner.result);
      effects.splice(0).forEach(effect => effect());
      return runner.result;
    },
    close() { closed = true; slots.forEach(slot => slot?.cleanup?.()); },
  };
  function schedule() {
    if (scheduled || closed) return;
    scheduled = true;
    queueMicrotask(() => { scheduled = false; if (!closed) runner.render(); });
  }
  return runner;
}
export const wait = ms => new Promise(done => setTimeout(done, ms));
