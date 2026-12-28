class SkipExemptTest {
  @Test
  @Disabled
  void disabled() {}

  @Ignore
  @Test
  void ignored() {}

  @TestFactory
  void factoryAssertsInItsDynamicTests() {}

  @Test
  void approval() {
    Approvals.verify(render());
  }

  void notATest() {}
}
