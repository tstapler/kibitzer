package form

func Check(name, email string) bool {
	return validateName(name) && validateEmail(email)
}
