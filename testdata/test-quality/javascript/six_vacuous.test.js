describe("six hand-built vacuous tests", () => {
  it("v1 empty", () => {});
  it("v2 calls only", () => { compute(); });
  it("v3 awaits only", async () => { await compute(); });
  it("v4 assigns only", () => { const r = compute(); void r; });
  it("v5 logs only", () => { console.log(compute()); });
  it("v6 try without assert", () => { try { compute(); } catch (e) {} });
});
