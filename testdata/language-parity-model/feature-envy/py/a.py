class Data:
    def __init__(self):
        self.a = 1
    def total(self):
        return self.a

class U:
    def calc(self, d: Data):
        return d.a + d.b + d.c + d.d + d.e + d.f + self.n
