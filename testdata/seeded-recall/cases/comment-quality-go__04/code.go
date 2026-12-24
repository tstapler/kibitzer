package text

// Truncate is a function that takes a string called s and an integer called n. The purpose
// of this function is to make sure that the string that is returned is never longer than n
// characters. It does this by first checking whether the length of the string s is already less
// than or equal to n, and if that is the case then the original string is simply returned to
// the caller unchanged. Otherwise, in the case that the string is longer than n, the function
// slices the string from the start up to the position n and returns that slice instead. This
// function is useful whenever you need a shorter string and it is used in many places.
func Truncate(s string, n int) string {
	if len(s) <= n {
		return s
	}
	return s[:n]
}
