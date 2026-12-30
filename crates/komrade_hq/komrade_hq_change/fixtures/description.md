<!-- Say what it does, and why. -->
An order holds every parcel that it is sent in, and knows when the last one arrived.
A client follows it on the live stream, and never asks twice.

- `Order::take` takes a parcel in and moves the revision.
- An order that nobody knows answers `NotKnown`, with its number.
- The poll stays as it is: that is #107.
