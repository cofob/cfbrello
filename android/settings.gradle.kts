pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "cfbrello"
include(":app")

// The design system is not published for Android. DESIGN_SYSTEM_SOURCE can name a local clone.
val source = providers.environmentVariable("DESIGN_SYSTEM_SOURCE").orNull ?: "$rootDir/build/design-system"
val designSystem = File(source, "packages/design-system-android")
require(designSystem.isDirectory) { "Run android/scripts/design-system.sh first." }
includeBuild(designSystem)
