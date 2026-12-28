class Base:
    def __init__(self):
        self._secret = 1

class A(Base):
    def get(self):
        return self._secret

class B(Base):
    def other(self):
        return 2
