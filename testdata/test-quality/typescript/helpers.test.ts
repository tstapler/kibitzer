function assertSum(n: number) {
  expect(add(1, 2)).toBe(n);
}
const checkSum = (n: number) => {
  assertSum(n);
};
function unrelated() {
  add(1, 2);
}
function outer() {
  inner();
}
function inner() {
  expect(1).toBe(1);
}
function depth1() { depth2(); }
function depth2() { depth3(); }
function depth3() { expect(1).toBe(1); }

class Suite {
  helper() {
    expect(1).toBe(1);
  }
  noop() {
    add(1, 2);
  }
  run() {
    it("this helper asserts", () => {
      this.helper();
    });
    it("this helper does not assert", () => {
      this.noop();
    });
  }
}

it("lateHelper", () => {
  add(1, 2);
});
function lateHelper() {
  expect(1).toBe(1);
}

describe("helpers", () => {
  it("calls assertion helper", () => {
    checkSum(3);
  });
  it("calls helper that never asserts", () => {
    unrelated();
  });
  it("two hops", () => {
    outer();
  });
  it("three hops stays flagged", () => {
    depth1();
  });
  it("unresolved verifyAll", () => {
    verifyAll(add(1, 2));
  });
  it("uses a helper defined after a test of the same name", () => {
    lateHelper();
  });
});
