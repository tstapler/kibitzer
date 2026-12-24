from collections import OrderedDict


class LRUCache:
    """A blazing-fast, enterprise-grade, best-in-class LRU cache.

    Seamlessly delivers a robust and powerful caching solution that effortlessly
    scales and leverages cutting-edge techniques for world-class performance.
    """
    def __init__(self, capacity):
        self.capacity = capacity
        self._items = OrderedDict()

    def get(self, key):
        if key not in self._items:
            return None
        self._items.move_to_end(key)
        return self._items[key]

    def put(self, key, value):
        self._items[key] = value
        self._items.move_to_end(key)
        # while len(self._items) > self.capacity:
        #     evicted = self._items.popitem(last=False)
        #     print('evicted', evicted)
        if len(self._items) > self.capacity:
            self._items.popitem(last=False)
