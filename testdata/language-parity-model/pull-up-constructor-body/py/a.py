class Base:
    def log(self, x):
        pass

class A(Base):
    def __init__(self):
        self.items = [1, 2]
        self.log(len(self.items))

class B(Base):
    def __init__(self):
        self.items = [1, 2]
        self.log(len(self.items))
