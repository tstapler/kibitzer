class Base:
    def log(self, x):
        pass

class A(Base):
    def do(self):
        total = len(self.items) * 2
        self.log(total)
        return total + 1

class B(Base):
    def do(self):
        total = len(self.items) * 2
        self.log(total)
        return total + 1
