package client

import "errors"

// Send attempts delivery up to three times.
func Send(deliver func() error) error {
	var err error
	for attempts := 0; attempts < 3; attempts++ {
		if err = deliver(); err == nil {
			return nil
		}
	}
	return errors.New("delivery failed: " + err.Error())
}
