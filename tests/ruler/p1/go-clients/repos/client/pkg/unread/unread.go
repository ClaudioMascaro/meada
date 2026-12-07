// Package unread holds calls whose name is not written where they are made.
package unread

import (
	"context"
	"net/http"
	"net/url"
	"os"
	"strings"
)

const fragmentsHost = "http://fragments.example.test"

// The URL starts at a value a function returns.
func Returned() error {
	_, err := http.Get(returnedBase() + "/unread/returned")
	return err
}

func returnedBase() string {
	u, err := url.Parse(os.Getenv("UNREAD_RETURNED_URL"))
	if err != nil {
		return ""
	}
	return u.String()
}

// The URL starts at a parameter no call site names: the function is reached through a table.
var Parameter = map[string]func(string) error{"orders": fromParameter}

func fromParameter(base string) error {
	_, err := http.Get(base + "/unread/parameter")
	return err
}

// The path is read and the method is not.
func Fragments(ctx context.Context) error {
	req, err := http.NewRequestWithContext(ctx, strings.ToUpper("put"), fragmentsHost+"/unread/fragments", nil)
	if err != nil {
		return err
	}
	_, err = http.DefaultClient.Do(req)
	return err
}

// No part of the path is read.
func NoPath() error {
	_, err := http.Get(lookup())
	return err
}

func lookup() string {
	u, err := url.Parse(os.Getenv("UNREAD_NOPATH_URL"))
	if err != nil {
		return ""
	}
	u.Path = "/unread/no-path"
	return u.String()
}
