class Inner:
    def a(self): return 1
    def b(self): return 2
    def c(self): return 3

class Outer:
    def __init__(self):
        self.inner = Inner()
    def a(self):
        return self.inner.a()
    def b(self):
        return self.inner.b()
    def c(self):
        return self.inner.c()
