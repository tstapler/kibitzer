package form

func Check(name, email, zip string) bool {
	return validateName(name) && validateEmail(email)
}
