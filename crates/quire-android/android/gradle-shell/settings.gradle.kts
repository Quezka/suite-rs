pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // tesseract4android only (text from photos)
        maven("https://jitpack.io") { content { includeGroupByRegex("cz\\.adaptech(\\..*)?") } }
    }
}
rootProject.name = "QuirePreview"
include(":app")
