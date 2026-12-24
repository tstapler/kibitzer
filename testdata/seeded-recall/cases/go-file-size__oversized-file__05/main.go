package settings

import (
	"fmt"
	"strconv"
	"strings"
)

// GatewaySpec is the parsed form of a "gateway" configuration line.
type GatewaySpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseGateway(line string) (GatewaySpec, error) {
	var s GatewaySpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("gateway: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("gateway: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("gateway: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("gateway: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s GatewaySpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s GatewaySpec) Equal(o GatewaySpec) bool { return s == o }

func MergeGateway(base, over GatewaySpec) GatewaySpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// FirmwareSpec is the parsed form of a "firmware" configuration line.
type FirmwareSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseFirmware(line string) (FirmwareSpec, error) {
	var s FirmwareSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("firmware: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("firmware: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("firmware: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("firmware: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s FirmwareSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s FirmwareSpec) Equal(o FirmwareSpec) bool { return s == o }

func MergeFirmware(base, over FirmwareSpec) FirmwareSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// SessionSpec is the parsed form of a "session" configuration line.
type SessionSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseSession(line string) (SessionSpec, error) {
	var s SessionSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("session: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("session: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("session: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("session: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s SessionSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s SessionSpec) Equal(o SessionSpec) bool { return s == o }

func MergeSession(base, over SessionSpec) SessionSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// Device2Spec is the parsed form of a "device2" configuration line.
type Device2Spec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseDevice2(line string) (Device2Spec, error) {
	var s Device2Spec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("device2: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("device2: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("device2: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("device2: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s Device2Spec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s Device2Spec) Equal(o Device2Spec) bool { return s == o }

func MergeDevice2(base, over Device2Spec) Device2Spec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// BookingSpec is the parsed form of a "booking" configuration line.
type BookingSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseBooking(line string) (BookingSpec, error) {
	var s BookingSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("booking: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("booking: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("booking: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("booking: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s BookingSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s BookingSpec) Equal(o BookingSpec) bool { return s == o }

func MergeBooking(base, over BookingSpec) BookingSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// RoomSpec is the parsed form of a "room" configuration line.
type RoomSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseRoom(line string) (RoomSpec, error) {
	var s RoomSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("room: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("room: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("room: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("room: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s RoomSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s RoomSpec) Equal(o RoomSpec) bool { return s == o }

func MergeRoom(base, over RoomSpec) RoomSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}

// GuestSpec is the parsed form of a "guest" configuration line.
type GuestSpec struct {
	Name    string
	Enabled bool
	Limit   int
}

func ParseGuest(line string) (GuestSpec, error) {
	var s GuestSpec
	for _, part := range strings.Split(line, ";") {
		kv := strings.SplitN(strings.TrimSpace(part), "=", 2)
		if len(kv) != 2 {
			return s, fmt.Errorf("guest: malformed field %q", part)
		}
		switch kv[0] {
		case "name":
			s.Name = kv[1]
		case "enabled":
			b, err := strconv.ParseBool(kv[1])
			if err != nil {
				return s, fmt.Errorf("guest: enabled: %w", err)
			}
			s.Enabled = b
		case "limit":
			n, err := strconv.Atoi(kv[1])
			if err != nil {
				return s, fmt.Errorf("guest: limit: %w", err)
			}
			s.Limit = n
		default:
			return s, fmt.Errorf("guest: unknown key %q", kv[0])
		}
	}
	return s, nil
}

func (s GuestSpec) Format() string {
	return fmt.Sprintf("name=%s;enabled=%t;limit=%d", s.Name, s.Enabled, s.Limit)
}

func (s GuestSpec) Equal(o GuestSpec) bool { return s == o }

func MergeGuest(base, over GuestSpec) GuestSpec {
	if over.Name != "" {
		base.Name = over.Name
	}
	if over.Limit != 0 {
		base.Limit = over.Limit
	}
	base.Enabled = base.Enabled || over.Enabled
	return base
}
