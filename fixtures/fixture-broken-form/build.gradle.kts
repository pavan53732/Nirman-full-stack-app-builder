plugins {
    id("com.android.application") version "8.7.0" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
}

// This fixture is intentionally broken so that repair paths have a subject.
// The app module declares a dependency on a symbol that does not exist.
