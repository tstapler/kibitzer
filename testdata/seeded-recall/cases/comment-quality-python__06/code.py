class Counter:
    def __init__(self):
        self.hits = 0

    def record(self, weight):
        # increment hits by weight
        self.hits += weight
        return self.hits
