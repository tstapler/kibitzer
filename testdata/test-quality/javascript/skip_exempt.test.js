describe("exempt", () => {
  it.skip("skipped", () => {});
  xit("x skipped", () => {});
  it.todo("later");
  it("snapshot", () => {
    expect(render()).toMatchSnapshot();
  });
});
