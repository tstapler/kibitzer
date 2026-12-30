class EmptyTest {
  @Test
  void emptyBody() {}

  @Test
  void onlyCalls() {
    run();
  }

  @Test
  void onlyAssigns() {
    int r = add(1, 2);
  }

  @Test
  void expectedList() {
    expectedValues().forEach(v -> add(v, 1));
  }

  @Test
  void latchAwaitIsNotAwaitility() throws Exception {
    latch.await();
  }

  @Test
  void bareThrowOutsideIf() {
    throw new IllegalStateException();
  }

  abstract static class Base {
    @Test
    abstract void declaredOnly();
  }
}
