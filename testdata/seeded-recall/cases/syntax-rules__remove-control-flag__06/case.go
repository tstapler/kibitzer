package client

import "errors"

// Send attempts delivery up to three times.
func Send(deliver func() error) error {
	attempts := 0
	again := true
	var err error
	for again {
		err = deliver()
		attempts++
		if err == nil {
			again = false
		} else if attempts >= 3 {
			again = false
		}
	}
	if err != nil {
		return errors.New("delivery failed: " + err.Error())
	}
	return nil
}
