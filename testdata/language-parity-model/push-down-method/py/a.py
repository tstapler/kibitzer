class Base:
    def run(self):
        return 1

class A(Base):
    def go(self):
        return self.run()

class B(Base):
    def other(self):
        return 2
