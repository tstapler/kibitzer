import test from "ava";

describe("handles", () => {
  it("done called by the runner callback", (done) => {
    emitter.on("e", () => done());
    emitter.emit("e");
  });
  it("done passed on", (done) => {
    stream.on("end", done);
  });
  it("tape style t.equal", (t) => {
    t.equal(add(1, 2), 3);
  });
  it("t.end alone asserts nothing", (t) => {
    add(1, 2);
    t.end();
  });
  it("t.log alone asserts nothing", (t) => {
    t.log("hi");
    add(1, 2);
  });
  it.each([[1, 2]])("table params are data, not handles %i", (a, b) => {
    add(a, b);
  });
});
