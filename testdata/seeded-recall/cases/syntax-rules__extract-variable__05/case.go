package paging

// Page returns the items on the given 1-based page.
func Page(items []string, page, size int) []string {
	if page < 1 || size < 1 {
		return nil
	}
	if (page-1)*size >= len(items) {
		return nil
	}
	return items[(page-1)*size : min((page-1)*size+size, len(items))]
}

// PageCount returns how many pages hold total items.
func PageCount(total, size int) int {
	if size < 1 || total < 1 {
		return 0
	}
	return (total + size - 1) / size
}
