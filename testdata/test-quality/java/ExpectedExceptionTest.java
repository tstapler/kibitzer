class ExpectedExceptionTest {
  @Test(expected = IllegalStateException.class)
  void junit4Expected() {
    run();
  }

  @Test(expectedExceptions = IllegalStateException.class)
  public void testngExpected() {
    run();
  }

  @Test(expected=IllegalStateException.class)
  void junit4ExpectedWithoutSpaces() {
    run();
  }

  @Test(timeout = 100)
  void timeoutIsNotAnOracle() {
    run();
  }
}
