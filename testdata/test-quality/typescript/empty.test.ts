describe("vacuous", () => {
  it("empty body", () => {});
  it("only calls", () => {
    add(1, 2);
  });
  it("only awaits", async () => {
    await run();
  });
  test("function expression", function () {
    add(1, 2);
  });
  it("guard throw inside catch is propagation", () => {
    try {
      add(1, 2);
    } catch (e) {
      if (e) throw e;
    }
  });
  it("bare throw outside an if", () => {
    throw new Error("unreachable");
  });
});
